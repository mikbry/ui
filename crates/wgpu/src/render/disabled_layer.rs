//! Offscreen-layer-compositing GPU resources behind `Primitive::PushLayer`/
//! `Primitive::PopLayer` (#533) — see this module's own doc comment in
//! `render::mod`'s `mod disabled_layer;` declaration, and
//! `disabled_layer.wgsl`'s own doc, for the full "why" and the composite
//! math. This file owns only the GPU resources and the final composite
//! draw; rendering the layer's own children into [`DisabledLayerCompositor::layer_view`]
//! happens in [`super::Renderer::render`]'s own dispatch loop, via the
//! ordinary [`super::draw_pass_segment`] every other lane already uses —
//! the exact same shape [`super::backdrop::BackdropBlur`] follows for its
//! own pass 2 (composite only; pass 1's blur has no analog here).

/// Real offscreen-layer-compositing GPU resources (#533). See this module's
/// own doc.
#[derive(Debug)]
pub(crate) struct DisabledLayerCompositor {
    format: wgpu::TextureFormat,
    composite_pipeline: wgpu::RenderPipeline,
    /// Either [`disabled_layer.wgsl`]'s `fs_composite_1x`-compatible layout
    /// (binds `layer_tex`/`backdrop_tex`/`tex_sampler`) or its
    /// `fs_composite_msaa`-compatible one (binds `backdrop_tex`/
    /// `tex_sampler`/`layer_tex_ms`) — never both, chosen once in `new`
    /// from `sample_count`, which never changes after construction (see
    /// `Self::sample_count`'s own doc). [`Self::composite`] must build its
    /// one bind group to match whichever this is.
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
    /// [`Self::resize`].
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
        // #533 review round 4: which of `disabled_layer.wgsl`'s two entry
        // points this instance uses is fixed forever at construction, by
        // `sample_count` — never a per-draw choice — so only the one
        // matching bind group layout/entry point is ever built, not both.
        // See `fs_composite_msaa`'s own doc for why the MSAA case needs a
        // structurally different binding (the *raw*, unresolved attachment,
        // read with `textureLoad`, not `textureSample`) rather than just a
        // different shader body against the same bindings.
        let bind_group_layout = if sample_count <= 1 {
            device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
                label: Some("mikui-wgpu Disabled Layer Bind Group Layout (1x)"),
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
                ],
            })
        } else {
            device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
                label: Some("mikui-wgpu Disabled Layer Bind Group Layout (MSAA)"),
                entries: &[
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
                        ty: wgpu::BindingType::Texture {
                            // Multisampled textures can only be `textureLoad`-ed,
                            // never `textureSample`-d, so there is no sampler
                            // filtering to request here.
                            sample_type: wgpu::TextureSampleType::Float { filterable: false },
                            view_dimension: wgpu::TextureViewDimension::D2,
                            multisampled: true,
                        },
                        count: None,
                    },
                ],
            })
        };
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
            // Pass 2 draws into the *live* compositing attachment (the MSAA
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
                entry_point: Some(if sample_count <= 1 {
                    "fs_composite_1x"
                } else {
                    "fs_composite_msaa"
                }),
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
        let layer_msaa_view = create_layer_msaa_view(device, format, width, height, sample_count);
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
    /// (clamped) size is unchanged — mirrors [`super::backdrop::BackdropBlur::resize`].
    pub(crate) fn resize(&mut self, device: &wgpu::Device, width: u32, height: u32) {
        let (width, height) = (width.max(1), height.max(1));
        if width == self.width && height == self.height {
            return;
        }
        self.layer_view = create_layer_view(device, self.format, width, height);
        self.layer_msaa_view =
            create_layer_msaa_view(device, self.format, width, height, self.sample_count);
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
    /// `source` already holds, writing the result into `draw_target`
    /// (resolving into `resolve_target` under MSAA), scissored to `scissor`.
    ///
    /// `source` is the *texture* backing the live target (never just its
    /// view — `copy_texture_to_texture` needs a `&wgpu::Texture` to address
    /// as a copy source), snapshotted here into [`Self::backdrop_snapshot`]
    /// before the composite draw runs, because that draw must simultaneously
    /// write the same region `source`'s own view backs — a still-open pass
    /// can't read and write one texture at once (same constraint
    /// [`super::backdrop::BackdropBlur::composite`]'s own pass 1 exists to
    /// avoid, there via a blur instead of a copy). Only `scissor`'s own
    /// rect is copied (#533 review round 3) — the composite draw below
    /// never reads `backdrop_snapshot` outside the same scissor, so a
    /// full-framebuffer copy was pure waste, scaling with the whole
    /// viewport's size rather than the disabled widget's own.
    ///
    /// The caller must not hold an open render pass on `source`'s own view,
    /// `draw_target`, or `resolve_target` when this is called — mirrors
    /// [`super::backdrop::BackdropBlur::composite`]'s own contract.
    /// `(draw_target, resolve_target)` must be the same pair the
    /// surrounding UI pass segments composite into — the live MSAA color
    /// attachment (resolving into `source`'s own view) when MSAA is
    /// active, `source`'s own view directly otherwise — same choice
    /// `BackdropBlur::composite`'s own callers make.
    #[allow(clippy::too_many_arguments)] // mirrors BackdropBlur::composite's own escape hatch.
    pub(crate) fn composite(
        &self,
        device: &wgpu::Device,
        encoder: &mut wgpu::CommandEncoder,
        source: &wgpu::Texture,
        draw_target: &wgpu::TextureView,
        resolve_target: Option<&wgpu::TextureView>,
        scissor: (u32, u32, u32, u32),
    ) {
        // #533 review round 3: the composite draw below only ever *reads*
        // `backdrop_snapshot` through `scissor`'s own GPU scissor rect
        // (`pass.set_scissor_rect` below uses this exact tuple), so only
        // that rect needs a real snapshot — copying the whole target was
        // pure waste scaling with viewport size, not widget size (e.g. ten
        // small disabled buttons on a 3840x2160 RGBA8 target: ~316 MiB of
        // full-framebuffer copies a frame for backdrop snapshots that are
        // each read back through a scissor a tiny fraction of that size).
        let (x, y, width, height) = scissor;
        encoder.copy_texture_to_texture(
            wgpu::TexelCopyTextureInfo {
                texture: source,
                mip_level: 0,
                origin: wgpu::Origin3d { x, y, z: 0 },
                aspect: wgpu::TextureAspect::All,
            },
            wgpu::TexelCopyTextureInfo {
                texture: &self.backdrop_snapshot,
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

        // #533 review round 4: the MSAA path binds the *raw* multisampled
        // `layer_msaa_view` at binding 3 (never binding 0 — that slot
        // doesn't even exist in the MSAA bind group layout) so
        // `fs_composite_msaa` can `textureLoad` each sample's own real,
        // unresolved value instead of reading one resolved-and-rounded
        // average; see that function's own doc for why round 3's approach
        // (deriving a sample count from the resolved alpha) was wrong.
        let entries: Vec<wgpu::BindGroupEntry<'_>> = if self.sample_count <= 1 {
            vec![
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
            ]
        } else {
            vec![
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
                    resource: wgpu::BindingResource::TextureView(
                        self.layer_msaa_view
                            .as_ref()
                            .expect("sample_count > 1 must have built a layer_msaa_view"),
                    ),
                },
            ]
        };
        let bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("mikui-wgpu Disabled Layer Composite Bind Group"),
            layout: &self.bind_group_layout,
            entries: &entries,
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

/// Like [`super::create_msaa_color_view`] (same size/sample-count shape as
/// [`super::Renderer`]'s own `msaa_color_view`, which the layer's children
/// draw into alongside the real one), but with `TEXTURE_BINDING` on top of
/// `RENDER_ATTACHMENT` (#533 review round 4) — `fs_composite_msaa` needs to
/// *read* this attachment, not just resolve from it, so it can't reuse that
/// shared helper, whose own texture is never meant to be sampled (`Renderer`
/// only ever resolves it into the single-sample intermediate). Built from
/// this struct's own `format` parameter rather than the shared helper's
/// hardcoded `INTERMEDIATE_FORMAT`, matching [`create_layer_view`]'s own
/// choice — tests build a [`DisabledLayerCompositor`] against
/// `OffscreenRenderer`'s `Rgba8Unorm`, not the real renderer's linear
/// intermediate format.
fn create_layer_msaa_view(
    device: &wgpu::Device,
    format: wgpu::TextureFormat,
    width: u32,
    height: u32,
    sample_count: u32,
) -> Option<wgpu::TextureView> {
    if sample_count <= 1 {
        return None;
    }
    let texture = device.create_texture(&wgpu::TextureDescriptor {
        label: Some("mikui-wgpu Disabled Layer MSAA Scratch"),
        size: wgpu::Extent3d {
            width,
            height,
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count,
        dimension: wgpu::TextureDimension::D2,
        format,
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING,
        view_formats: &[],
    });
    Some(texture.create_view(&wgpu::TextureViewDescriptor::default()))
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

        /// Clear an arbitrary view to a flat color and store it — like
        /// [`OffscreenRenderer::clear`], but against any view, not just the
        /// host's own (here: a [`DisabledLayerCompositor`]'s own
        /// `layer_view`, which `OffscreenRenderer` doesn't own). `color` is
        /// written verbatim — wgpu's `LoadOp::Clear` is not itself a
        /// blend — so a premultiplied value (e.g. half-alpha white as
        /// `{0.5, 0.5, 0.5, 0.5}`) must be passed pre-multiplied, exactly
        /// as a real straight-alpha-over-transparent UI draw would leave
        /// it.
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

        /// #533 review: `composite_tracks_the_live_backdrop_not_a_cached_snapshot`'s
        /// own `over_red != over_blue` and the no-op test below both pass
        /// under a *wrong* "un-premultiply first" formula just as readily
        /// as the correct one — neither pins a numeric value, so neither
        /// would catch that kind of regression (caught here only by hand-
        /// deriving an expected value against the real two-stage model —
        /// see `disabled_layer.wgsl`'s own doc). This test pins that
        /// value: a half-alpha white layer (premultiplied `{0.5, 0.5,
        /// 0.5, 0.5}`, the shape a real straight-alpha-over-transparent
        /// UI draw leaves behind) over an opaque black backdrop.
        ///
        /// Hand-derived expected value, matching `disabled_layer.wgsl`'s
        /// `fs_composite_1x`/`composite_sample` exactly: `enabled_lin = layer.rgb +
        /// backdrop_lin*(1-layer.a) = 0.5 + 0*0.5 = 0.5`; `mixed_srgb =
        /// mix(linear_to_srgb(0), linear_to_srgb(0.5), 0.5) ≈
        /// mix(0, 0.7354, 0.5) ≈ 0.3677`; stored value (this format keeps
        /// everything in linear, see `INTERMEDIATE_FORMAT`'s own doc) =
        /// `srgb_to_linear(0.3677) ≈ 0.1114` → byte ≈ 28. A wide-ish
        /// tolerance (±6) absorbs 8-bit clear-color quantization (wgpu
        /// stores the `0.5` clear component as its nearest UNORM8 value,
        /// not an exact float) and GPU-vs-CPU transcendental rounding —
        /// still tight enough that a materially different formula (e.g.
        /// un-premultiplying `layer.rgb` to `1.0` before compositing)
        /// lands well outside it.
        #[test]
        fn composite_matches_the_hand_derived_group_opacity_formula() {
            let size = 32u32;
            let host = host(size, size);
            let compositor =
                DisabledLayerCompositor::new(host.device(), host.format(), size, size, 1);
            let center = size / 2;

            clear_view(
                host.device(),
                host.queue(),
                compositor.layer_view(),
                wgpu::Color {
                    r: 0.5,
                    g: 0.5,
                    b: 0.5,
                    a: 0.5,
                },
            );
            host.clear(wgpu::Color {
                r: 0.0,
                g: 0.0,
                b: 0.0,
                a: 1.0,
            });
            let mut encoder =
                host.device()
                    .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                        label: Some("disabled_layer pinned-value test encoder"),
                    });
            compositor.composite(
                host.device(),
                &mut encoder,
                host.texture(),
                host.view(),
                None,
                (0, 0, size, size),
            );
            host.queue().submit(Some(encoder.finish()));
            let result = pixel_at(
                &host.read_rgba().expect("pinned-value readback"),
                size,
                center,
                center,
            );

            let expected = 28i32;
            let tolerance = 6i32;
            for (channel, name) in [(result[0], "R"), (result[1], "G"), (result[2], "B")] {
                let diff = (channel as i32 - expected).abs();
                assert!(
                    diff <= tolerance,
                    "{name} channel {channel} should land within {tolerance} of the \
                     hand-derived expected value {expected} (result={result:?})"
                );
            }
            assert_eq!(result[3], 255, "the composite's own alpha must be opaque");
        }

        /// #533 core acceptance criterion, mirroring
        /// `backdrop::tests::gpu::interior_tracks_the_live_backdrop_not_a_static_texture`:
        /// the compositor must read whatever is *actually* behind it this
        /// frame (via its own fresh `copy_texture_to_texture` snapshot),
        /// never a stale backdrop captured once at construction — the
        /// entire reason `composite` snapshots `source` on every call
        /// instead of caching it in `new`.
        #[test]
        fn composite_tracks_the_live_backdrop_not_a_cached_snapshot() {
            let size = 32u32;
            let host = host(size, size);
            let compositor =
                DisabledLayerCompositor::new(host.device(), host.format(), size, size, 1);
            let center = size / 2;

            // A half-alpha white layer so the backdrop actually shows
            // through — a fully opaque layer would make the backdrop
            // irrelevant to the result, defeating the point of this test.
            clear_view(
                host.device(),
                host.queue(),
                compositor.layer_view(),
                wgpu::Color {
                    r: 0.5,
                    g: 0.5,
                    b: 0.5,
                    a: 0.5,
                },
            );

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
                            label: Some("disabled_layer red test encoder"),
                        });
                compositor.composite(
                    host.device(),
                    &mut encoder,
                    host.texture(),
                    host.view(),
                    None,
                    (0, 0, size, size),
                );
                host.queue().submit(Some(encoder.finish()));
            }
            let over_red = pixel_at(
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
                            label: Some("disabled_layer blue test encoder"),
                        });
                compositor.composite(
                    host.device(),
                    &mut encoder,
                    host.texture(),
                    host.view(),
                    None,
                    (0, 0, size, size),
                );
                host.queue().submit(Some(encoder.finish()));
            }
            let over_blue = pixel_at(
                &host.read_rgba().expect("blue readback"),
                size,
                center,
                center,
            );

            assert_ne!(
                over_red, over_blue,
                "the same half-alpha layer composited over two different \
                 backdrops must produce two different results — red gave \
                 {over_red:?}, blue gave {over_blue:?}"
            );
        }

        /// Validates the assumption [`super::super::super::layer_scissor`]'s
        /// own doc relies on (#533): where the layer is fully transparent
        /// — every pixel outside a disabled widget's own footprint — the
        /// composite must be a no-op, leaving the backdrop exactly as it
        /// was. This is what lets the real dispatch loop scissor the
        /// composite draw to the widget's own `rect` (or skip it under a
        /// narrowed clip) without touching the rest of the frame, instead
        /// of always touching the whole viewport.
        #[test]
        fn composite_is_a_no_op_where_the_layer_is_fully_transparent() {
            let size = 32u32;
            let host = host(size, size);
            let compositor =
                DisabledLayerCompositor::new(host.device(), host.format(), size, size, 1);
            let center = size / 2;

            clear_view(
                host.device(),
                host.queue(),
                compositor.layer_view(),
                wgpu::Color::TRANSPARENT,
            );

            let backdrop = wgpu::Color {
                r: 0.2,
                g: 0.6,
                b: 0.9,
                a: 1.0,
            };
            host.clear(backdrop);
            let before = pixel_at(
                &host.read_rgba().expect("pre-composite readback"),
                size,
                center,
                center,
            );

            let mut encoder =
                host.device()
                    .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                        label: Some("disabled_layer no-op test encoder"),
                    });
            compositor.composite(
                host.device(),
                &mut encoder,
                host.texture(),
                host.view(),
                None,
                (0, 0, size, size),
            );
            host.queue().submit(Some(encoder.finish()));
            let after = pixel_at(
                &host.read_rgba().expect("post-composite readback"),
                size,
                center,
                center,
            );

            assert_eq!(
                before, after,
                "a fully transparent layer must leave the backdrop \
                 byte-for-byte unchanged, before={before:?} after={after:?}"
            );
        }

        /// #533 review round 3: `composite`'s own backdrop-snapshot copy
        /// must address the *scissor*'s own origin/extent, not always
        /// `(0, 0)..(width, height)` — a full-framebuffer copy for every
        /// disabled widget regardless of its own (usually tiny) footprint
        /// was the finding (ten small disabled buttons on a 3840x2160
        /// target would copy ~316 MiB a frame just for this).
        ///
        /// Sets up a backdrop with two distinct halves — solid RED on the
        /// left, solid BLUE on the right (a scissored draw, not two
        /// clears: `LoadOp::Clear` always touches the *whole* attachment,
        /// scissor or not) — then composites with a scissor covering only
        /// the *right* half, at a non-zero origin (`(16, 0, 16, 32)`): if
        /// the snapshot copy were still unconditionally sourced from
        /// `(0, 0)`, a pixel at the scissor's own near edge would
        /// incorrectly read back the texture's *left*-half (red) content
        /// shifted into place, not the real blue backdrop actually behind
        /// it there.
        #[test]
        fn composite_snapshots_only_the_scissor_rect_not_the_whole_backdrop() {
            let size = 32u32;
            let host = host(size, size);
            let format = host.format();
            let compositor = DisabledLayerCompositor::new(host.device(), format, size, size, 1);

            clear_view(
                host.device(),
                host.queue(),
                compositor.layer_view(),
                wgpu::Color {
                    r: 0.5,
                    g: 0.5,
                    b: 0.5,
                    a: 0.5,
                },
            );

            // Left half red (plain clear), right half blue (a scissored
            // draw — `LoadOp::Clear` is never itself scissor-restricted).
            host.clear(wgpu::Color {
                r: 1.0,
                g: 0.0,
                b: 0.0,
                a: 1.0,
            });
            let shader = host
                .device()
                .create_shader_module(wgpu::ShaderModuleDescriptor {
                    label: Some("disabled_layer scissor-copy test solid-blue shader"),
                    source: wgpu::ShaderSource::Wgsl(
                        r#"
struct VsOut {
    @builtin(position) pos: vec4<f32>,
};

@vertex
fn vs_fullscreen(@builtin(vertex_index) vi: u32) -> VsOut {
    var clip = array<vec2<f32>, 3>(
        vec2<f32>(-1.0, -1.0),
        vec2<f32>( 3.0, -1.0),
        vec2<f32>(-1.0,  3.0),
    );
    var out: VsOut;
    out.pos = vec4<f32>(clip[vi], 0.0, 1.0);
    return out;
}

@fragment
fn fs_solid_blue() -> @location(0) vec4<f32> {
    return vec4<f32>(0.0, 0.0, 1.0, 1.0);
}
"#
                        .into(),
                    ),
                });
            let layout = host
                .device()
                .create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
                    label: Some("disabled_layer scissor-copy test solid-blue layout"),
                    bind_group_layouts: &[],
                    immediate_size: 0,
                });
            let pipeline = host
                .device()
                .create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                    label: Some("disabled_layer scissor-copy test solid-blue pipeline"),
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
                        entry_point: Some("fs_solid_blue"),
                        compilation_options: wgpu::PipelineCompilationOptions::default(),
                        targets: &[Some(wgpu::ColorTargetState {
                            format,
                            blend: None,
                            write_mask: wgpu::ColorWrites::ALL,
                        })],
                    }),
                    multiview_mask: None,
                    cache: None,
                });
            {
                let mut encoder =
                    host.device()
                        .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                            label: Some("disabled_layer scissor-copy test half-draw encoder"),
                        });
                {
                    let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                        label: Some("disabled_layer scissor-copy test half-draw pass"),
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
                    pass.set_pipeline(&pipeline);
                    pass.set_scissor_rect(size / 2, 0, size / 2, size);
                    pass.draw(0..3, 0..1);
                }
                host.queue().submit(Some(encoder.finish()));
            }
            let before = host.read_rgba().expect("pre-composite readback");
            assert_eq!(
                pixel_at(&before, size, size / 4, size / 2),
                [255, 0, 0, 255],
                "sanity: the left half must be plain red before compositing"
            );
            assert_eq!(
                pixel_at(&before, size, size * 3 / 4, size / 2),
                [0, 0, 255, 255],
                "sanity: the right half must be plain blue before compositing"
            );

            // Composite scissored to the right half only, at a non-zero
            // origin — the case a copy still hardcoded to `(0, 0)` gets
            // wrong.
            let mut encoder =
                host.device()
                    .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                        label: Some("disabled_layer scissor-copy test composite encoder"),
                    });
            compositor.composite(
                host.device(),
                &mut encoder,
                host.texture(),
                host.view(),
                None,
                (size / 2, 0, size / 2, size),
            );
            host.queue().submit(Some(encoder.finish()));
            let after = host.read_rgba().expect("post-composite readback");

            let left = pixel_at(&after, size, size / 4, size / 2);
            assert_eq!(
                left,
                [255, 0, 0, 255],
                "the left half sits outside the composite's own scissor and must stay \
                 untouched — got {left:?}"
            );

            // Hand-derived exactly like `composite_matches_the_hand_derived_group_opacity_formula`,
            // but against a BLUE backdrop instead of black: `enabled_lin =
            // (0.5,0.5,0.5) + (0,0,1)*0.5 = (0.5,0.5,1.0)`; R/G channels
            // reduce to the same `mix(0, linear_to_srgb(0.5), 0.5)` as that
            // test (expected byte ~28); B is `mix(linear_to_srgb(1),
            // linear_to_srgb(1), 0.5) = 1.0` (expected byte 255). If the
            // snapshot copy were still reading from `(0, 0)` regardless of
            // `scissor`, this pixel would instead see the *red* half's
            // content shifted into place and land near (255, 28, 28)
            // instead — clearly outside this tolerance.
            let right = pixel_at(&after, size, size * 3 / 4, size / 2);
            let expected = [28i32, 28i32, 255i32];
            let tolerance = 8i32;
            for (channel, (got, name)) in right[..3].iter().zip(["R", "G", "B"]).enumerate() {
                let diff = (*got as i32 - expected[channel]).abs();
                assert!(
                    diff <= tolerance,
                    "{name} channel {got} should land within {tolerance} of the \
                     hand-derived expected value {} for a composite correctly \
                     reading the *blue* right-half backdrop through its own \
                     scissor-scoped snapshot — got {right:?}. A copy still \
                     sourced from (0, 0) regardless of `scissor` would instead \
                     read the red left half's content here.",
                    expected[channel]
                );
            }
        }

        /// Resolve `view` (an MSAA attachment of `sample_count` samples) into
        /// a fresh single-sample RGBA8 texture and read it back — the same
        /// shape [`super::super::read_rgba`] gives `host`'s own target, but
        /// for an arbitrary caller-owned MSAA view, which `OffscreenRenderer`
        /// has no accessor for. A bare `load: Load` pass with no draw call
        /// still performs the implicit MSAA resolve on end — the resolve is
        /// driven by whatever the attachment already holds, not by this
        /// pass's own (empty) draw list.
        fn resolve_and_read(
            device: &wgpu::Device,
            queue: &wgpu::Queue,
            view: &wgpu::TextureView,
            format: wgpu::TextureFormat,
            size: u32,
        ) -> [u8; 4] {
            let resolve_texture = device.create_texture(&wgpu::TextureDescriptor {
                label: Some("disabled_layer MSAA test resolve target"),
                size: wgpu::Extent3d {
                    width: size,
                    height: size,
                    depth_or_array_layers: 1,
                },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format,
                usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
                view_formats: &[],
            });
            let resolve_view = resolve_texture.create_view(&wgpu::TextureViewDescriptor::default());

            let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("disabled_layer MSAA test resolve-only encoder"),
            });
            {
                let _pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                    label: Some("disabled_layer MSAA test resolve-only pass"),
                    color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                        view,
                        depth_slice: None,
                        resolve_target: Some(&resolve_view),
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
            }

            let unpadded_bpr = size * 4;
            let padded_bpr = unpadded_bpr.div_ceil(wgpu::COPY_BYTES_PER_ROW_ALIGNMENT)
                * wgpu::COPY_BYTES_PER_ROW_ALIGNMENT;
            let readback = device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("disabled_layer MSAA test readback buffer"),
                size: (padded_bpr as u64) * (size as u64),
                usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
                mapped_at_creation: false,
            });
            encoder.copy_texture_to_buffer(
                wgpu::TexelCopyTextureInfo {
                    texture: &resolve_texture,
                    mip_level: 0,
                    origin: wgpu::Origin3d::ZERO,
                    aspect: wgpu::TextureAspect::All,
                },
                wgpu::TexelCopyBufferInfo {
                    buffer: &readback,
                    layout: wgpu::TexelCopyBufferLayout {
                        offset: 0,
                        bytes_per_row: Some(padded_bpr),
                        rows_per_image: Some(size),
                    },
                },
                wgpu::Extent3d {
                    width: size,
                    height: size,
                    depth_or_array_layers: 1,
                },
            );
            queue.submit(Some(encoder.finish()));

            let slice = readback.slice(..);
            let (tx, rx) = std::sync::mpsc::channel();
            slice.map_async(wgpu::MapMode::Read, move |result| {
                let _ = tx.send(result);
            });
            device
                .poll(wgpu::PollType::wait_indefinitely())
                .expect("device poll for MSAA test readback must succeed");
            rx.recv()
                .expect("map callback channel must not drop")
                .expect("MSAA test readback buffer map must succeed");
            let data = slice
                .get_mapped_range()
                .expect("MSAA test readback buffer must be mapped");
            let center = (size / 2) as usize;
            let row_start = center * padded_bpr as usize;
            let px = row_start + center * 4;
            [data[px], data[px + 1], data[px + 2], data[px + 3]]
        }

        /// Builds a backend-position-independent MSAA attachment holding a
        /// KNOWN per-sample split: `@builtin(sample_index)` forces one
        /// fragment-shader invocation per sample (no real antialiased
        /// geometry, no assumption about where a GPU places its own MSAA
        /// sample points), writing every even sample index red and every
        /// odd one blue, verbatim (`blend: None`). Shared by both of this
        /// module's MSAA-preservation tests below — the only thing that
        /// differs between them is what the composite draw itself does to
        /// (some of) those samples afterward.
        fn draw_sample_pattern(
            device: &wgpu::Device,
            queue: &wgpu::Queue,
            format: wgpu::TextureFormat,
            size: u32,
            sample_count: u32,
        ) -> (wgpu::Texture, wgpu::TextureView) {
            let draw_texture = device.create_texture(&wgpu::TextureDescriptor {
                label: Some("disabled_layer MSAA test draw attachment"),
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
            let draw_view = draw_texture.create_view(&wgpu::TextureViewDescriptor::default());

            let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
                label: Some("disabled_layer MSAA test sample-pattern shader"),
                source: wgpu::ShaderSource::Wgsl(
                    r#"
struct VsOut {
    @builtin(position) pos: vec4<f32>,
};

@vertex
fn vs_fullscreen(@builtin(vertex_index) vi: u32) -> VsOut {
    var clip = array<vec2<f32>, 3>(
        vec2<f32>(-1.0, -1.0),
        vec2<f32>( 3.0, -1.0),
        vec2<f32>(-1.0,  3.0),
    );
    var out: VsOut;
    out.pos = vec4<f32>(clip[vi], 0.0, 1.0);
    return out;
}

@fragment
fn fs_sample_pattern(@builtin(sample_index) idx: u32) -> @location(0) vec4<f32> {
    if (idx % 2u == 0u) {
        return vec4<f32>(1.0, 0.0, 0.0, 1.0);
    }
    return vec4<f32>(0.0, 0.0, 1.0, 1.0);
}
"#
                    .into(),
                ),
            });
            let pattern_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
                label: Some("disabled_layer MSAA test sample-pattern layout"),
                bind_group_layouts: &[],
                immediate_size: 0,
            });
            let pattern_pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some("disabled_layer MSAA test sample-pattern pipeline"),
                layout: Some(&pattern_layout),
                vertex: wgpu::VertexState {
                    module: &shader,
                    entry_point: Some("vs_fullscreen"),
                    compilation_options: wgpu::PipelineCompilationOptions::default(),
                    buffers: &[],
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
                    entry_point: Some("fs_sample_pattern"),
                    compilation_options: wgpu::PipelineCompilationOptions::default(),
                    targets: &[Some(wgpu::ColorTargetState {
                        format,
                        blend: None,
                        write_mask: wgpu::ColorWrites::ALL,
                    })],
                }),
                multiview_mask: None,
                cache: None,
            });

            let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("disabled_layer MSAA test pattern-draw encoder"),
            });
            {
                let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                    label: Some("disabled_layer MSAA test pattern-draw pass"),
                    color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                        view: &draw_view,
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
                pass.set_pipeline(&pattern_pipeline);
                pass.draw(0..3, 0..1);
            }
            queue.submit(Some(encoder.finish()));

            (draw_texture, draw_view)
        }

        /// #533 review round 2: pins exactly the failure
        /// `disabled_layer.wgsl`'s `fs_composite_msaa` doc now describes —
        /// compositing a fully transparent layer must leave *every* MSAA
        /// sample of the live attachment untouched, not just leave the
        /// sample average looking right by coincidence.
        ///
        /// [`draw_sample_pattern`] gives a known purple-ish average (half
        /// red, half blue) at 4x MSAA — the ground truth this test compares
        /// against.
        ///
        /// The layer is cleared fully transparent and the backdrop
        /// (`source`) is cleared to solid green, a color that appears
        /// nowhere else in this test — so the *old*, buggy formula (which
        /// replaces every sample with the resolved backdrop regardless of
        /// the layer's own coverage) is unambiguously distinguishable from
        /// the fix (`discard`, which must leave the red/blue split exactly
        /// as it was): the buggy formula resolves to solid green; the fixed
        /// one resolves back to the same red/blue average measured before
        /// compositing ran.
        #[test]
        fn composite_preserves_msaa_samples_at_zero_layer_coverage() {
            let size = 32u32;
            let sample_count = 4u32;
            let host = host(size, size);
            let format = host.format();

            let (_draw_texture, draw_view) =
                draw_sample_pattern(host.device(), host.queue(), format, size, sample_count);

            let before = resolve_and_read(host.device(), host.queue(), &draw_view, format, size);
            assert!(
                before[0] > 64 && before[2] > 64 && before[1] == 0,
                "sanity: the red/blue sample pattern must resolve to a \
                 genuine ~50/50 mix of both channels (not a flat red, \
                 blue, or black pixel), or this test would not be \
                 exercising a real per-sample split — got {before:?}"
            );

            // `source`/`backdrop_snapshot`: a solid green single-sample
            // texture — a color that appears nowhere else here, so an
            // old-formula regression (replacing every sample with this
            // backdrop regardless of layer coverage) is unmistakable.
            host.clear(wgpu::Color {
                r: 0.0,
                g: 1.0,
                b: 0.0,
                a: 1.0,
            });

            let compositor =
                DisabledLayerCompositor::new(host.device(), format, size, size, sample_count);
            // #533 review round 4: clear the *raw* MSAA attachment
            // `fs_composite_msaa` actually reads now, not the resolved
            // `layer_view` — clearing the latter would leave the former
            // (whatever `new` happened to initialize it to) untouched, so
            // the test would no longer be exercising what it claims to.
            clear_view(
                host.device(),
                host.queue(),
                compositor
                    .layer_msaa_view()
                    .expect("sample_count > 1 must build a layer_msaa_view"),
                wgpu::Color::TRANSPARENT,
            );

            let mut encoder =
                host.device()
                    .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                        label: Some("disabled_layer MSAA test composite encoder"),
                    });
            compositor.composite(
                host.device(),
                &mut encoder,
                host.texture(),
                &draw_view,
                None,
                (0, 0, size, size),
            );
            host.queue().submit(Some(encoder.finish()));

            let after = resolve_and_read(host.device(), host.queue(), &draw_view, format, size);

            assert_ne!(
                [after[0], after[1], after[2]],
                [0u8, 255u8, 0u8],
                "composite must not have replaced every sample with the \
                 resolved green backdrop — that is exactly the pre-fix \
                 bug this test pins; got {after:?}"
            );
            assert_eq!(
                before, after,
                "a fully transparent disabled layer must leave every MSAA \
                 sample exactly as it was, not just leave the resolved \
                 average looking unchanged — before={before:?} after={after:?}"
            );
        }

        /// #533 review round 4: round 3's `fs_composite_msaa` (then named
        /// `fs_composite`) derived "how many samples does the layer's own
        /// geometry cover" from the *resolved* alpha's magnitude
        /// (`round(layer.a * SAMPLE_COUNT)`). That conflates two different
        /// things that both shrink the same resolved alpha — a partial AA
        /// edge, and a fully-covered but *translucent material* — and a
        /// low-but-uniform material alpha rounds down to zero covered
        /// samples just as readily as a mostly-uncovered edge pixel does.
        /// shadcn's own Outline button recipe hits this directly: its idle
        /// fill is a deliberately faint `/30`-opacity tint
        /// (`theme.rs`'s own `button_style_outline_idle_fill_is_a_faint_input_tint_not_muted`
        /// pins alpha `< 0.1`) that covers a button's *entire* interior,
        /// not an edge — at 4x MSAA, round 3's formula rounded that down to
        /// zero covered samples everywhere, discarding the whole fill.
        ///
        /// Reads the real alpha straight from [`crate::theme::WgpuTheme`]
        /// rather than a hardcoded stand-in, so this test tracks whatever
        /// that token actually resolves to, and hand-derives the expected
        /// composite byte from it with the same CPU-side
        /// `srgb_to_linear`/`linear_to_srgb` this crate's own GPU shader
        /// mirrors in WGSL (see `disabled_layer.wgsl`'s own doc), rather
        /// than pinning a byte value that would silently stop meaning
        /// anything once the token's exact hue/alpha drifted.
        #[test]
        fn composite_preserves_a_fully_covered_low_alpha_material_fill() {
            use crate::theme::{ButtonSize, ButtonVariant, WgpuTheme};
            use crate::types::{linear_to_srgb, srgb_to_linear};

            let size = 32u32;
            let sample_count = 4u32;
            let host = host(size, size);
            let format = host.format();

            // `WgpuTheme::dark()`, not `::default()` — `default` resolves
            // the *host OS's* current light/dark appearance, so it is not
            // deterministic across machines/CI; shadcn's `dark:bg-input/30`
            // recipe (the one this test exercises) only applies in dark
            // mode.
            let alpha = WgpuTheme::dark()
                .button_style(ButtonVariant::Outline, ButtonSize::Default)
                .idle_fill
                .a;
            assert!(
                alpha > 0.0 && alpha < 0.1,
                "sanity: this test only exercises the reported regression \
                 if Outline's own idle fill is still a faint, low (but \
                 nonzero) alpha tint — got {alpha}"
            );

            // Backdrop: solid black, so the hand-derivation below reduces
            // to the same `mix(linear_to_srgb(0), ..., 0.5)` shape
            // `composite_matches_the_hand_derived_group_opacity_formula`
            // already uses.
            host.clear(wgpu::Color {
                r: 0.0,
                g: 0.0,
                b: 0.0,
                a: 1.0,
            });

            let compositor =
                DisabledLayerCompositor::new(host.device(), format, size, size, sample_count);
            // The layer's fill genuinely, fully covers this pixel — no AA
            // edge here at all, just the material's own low alpha,
            // identical on every sample (straight color is white: r=g=b=a
            // premultiplied means straight_rgb = rgb/a = (1,1,1)).
            clear_view(
                host.device(),
                host.queue(),
                compositor
                    .layer_msaa_view()
                    .expect("sample_count > 1 must build a layer_msaa_view"),
                wgpu::Color {
                    r: alpha as f64,
                    g: alpha as f64,
                    b: alpha as f64,
                    a: alpha as f64,
                },
            );

            let draw_texture = host.device().create_texture(&wgpu::TextureDescriptor {
                label: Some("disabled_layer low-alpha-fill test draw attachment"),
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
            let draw_view = draw_texture.create_view(&wgpu::TextureViewDescriptor::default());
            // Pre-existing content distinct from both black (the backdrop)
            // and the expected dim composite result, so "nothing happened"
            // (round 3's bug: every sample discarded) is unmistakable.
            clear_view(
                host.device(),
                host.queue(),
                &draw_view,
                wgpu::Color {
                    r: 0.0,
                    g: 1.0,
                    b: 0.0,
                    a: 1.0,
                },
            );

            let mut encoder =
                host.device()
                    .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                        label: Some("disabled_layer low-alpha-fill test composite encoder"),
                    });
            compositor.composite(
                host.device(),
                &mut encoder,
                host.texture(),
                &draw_view,
                None,
                (0, 0, size, size),
            );
            host.queue().submit(Some(encoder.finish()));

            let after = resolve_and_read(host.device(), host.queue(), &draw_view, format, size);

            // Same two-step formula `disabled_layer.wgsl`'s `composite_sample`
            // applies on the GPU: `enabled_lin = layer.rgb + backdrop*(1 -
            // layer.a)` with `backdrop = 0` reduces to `layer.rgb = alpha`
            // on every channel; then the 50% direct-sRGB group-opacity mix
            // toward the (black) backdrop.
            let mixed_srgb = 0.5 * linear_to_srgb(alpha);
            let expected_component = srgb_to_linear(mixed_srgb);
            let expected_byte = (expected_component * 255.0).round() as i32;
            let tolerance = 8i32;
            for (channel, name) in [(after[0], "R"), (after[1], "G"), (after[2], "B")] {
                let diff = (channel as i32 - expected_byte).abs();
                assert!(
                    diff <= tolerance,
                    "{name} channel {channel} should land within {tolerance} of the \
                     hand-derived expected value {expected_byte} for a fully-covered, \
                     low-alpha ({alpha}) disabled fill — got {after:?}. Round 3's bug \
                     discarded every sample here (rounding {alpha} * {sample_count} \
                     down to zero covered samples), leaving the pre-existing green \
                     (0, 255, 0, 255) untouched instead."
                );
            }
        }

        /// Draw a fullscreen triangle whose fragment shader only writes
        /// samples `2` and `3` of a 4x MSAA attachment — `idx == 0 || idx
        /// == 1` discards, leaving those two samples at whatever the
        /// attachment already held (same `@builtin(sample_index)`
        /// per-invocation mechanism [`draw_sample_pattern`] and
        /// `disabled_layer.wgsl`'s own `fs_composite_msaa` both rely on).
        /// `load` controls whether this draw clears first (`true`, for
        /// building the layer's own selective-coverage content from
        /// nothing) or loads the attachment's existing content (`false`,
        /// for the "a later draw covers only some of those samples"
        /// scenario — see
        /// `composite_preserves_msaa_samples_at_partial_layer_coverage`'s
        /// own doc).
        fn draw_touching_only_samples_two_and_three(
            device: &wgpu::Device,
            queue: &wgpu::Queue,
            format: wgpu::TextureFormat,
            view: &wgpu::TextureView,
            sample_count: u32,
            color: [f32; 4],
            load: bool,
        ) {
            let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
                label: Some("disabled_layer MSAA test samples-2-3-only shader"),
                source: wgpu::ShaderSource::Wgsl(
                    format!(
                        r#"
struct VsOut {{
    @builtin(position) pos: vec4<f32>,
}};

@vertex
fn vs_fullscreen(@builtin(vertex_index) vi: u32) -> VsOut {{
    var clip = array<vec2<f32>, 3>(
        vec2<f32>(-1.0, -1.0),
        vec2<f32>( 3.0, -1.0),
        vec2<f32>(-1.0,  3.0),
    );
    var out: VsOut;
    out.pos = vec4<f32>(clip[vi], 0.0, 1.0);
    return out;
}}

@fragment
fn fs_samples_2_3_only(@builtin(sample_index) idx: u32) -> @location(0) vec4<f32> {{
    if (idx == 2u || idx == 3u) {{
        return vec4<f32>({}, {}, {}, {});
    }}
    discard;
}}
"#,
                        color[0], color[1], color[2], color[3]
                    )
                    .into(),
                ),
            });
            let layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
                label: Some("disabled_layer MSAA test samples-2-3-only layout"),
                bind_group_layouts: &[],
                immediate_size: 0,
            });
            let pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some("disabled_layer MSAA test samples-2-3-only pipeline"),
                layout: Some(&layout),
                vertex: wgpu::VertexState {
                    module: &shader,
                    entry_point: Some("vs_fullscreen"),
                    compilation_options: wgpu::PipelineCompilationOptions::default(),
                    buffers: &[],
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
                    entry_point: Some("fs_samples_2_3_only"),
                    compilation_options: wgpu::PipelineCompilationOptions::default(),
                    targets: &[Some(wgpu::ColorTargetState {
                        format,
                        blend: None,
                        write_mask: wgpu::ColorWrites::ALL,
                    })],
                }),
                multiview_mask: None,
                cache: None,
            });

            let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("disabled_layer MSAA test samples-2-3-only encoder"),
            });
            {
                let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                    label: Some("disabled_layer MSAA test samples-2-3-only pass"),
                    color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                        view,
                        depth_slice: None,
                        resolve_target: None,
                        ops: wgpu::Operations {
                            load: if load {
                                wgpu::LoadOp::Load
                            } else {
                                wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT)
                            },
                            store: wgpu::StoreOp::Store,
                        },
                    })],
                    depth_stencil_attachment: None,
                    timestamp_writes: None,
                    occlusion_query_set: None,
                    multiview_mask: None,
                });
                pass.set_pipeline(&pipeline);
                pass.draw(0..3, 0..1);
            }
            queue.submit(Some(encoder.finish()));
        }

        /// #533 review round 3 found that round 2's fix only handled
        /// `layer.a == 0.0` (a plain `discard`): a *partially* covered
        /// pixel still replaced every sample uniformly with one resolved-
        /// average color. Round 3's own attempted fix (`round(layer.a *
        /// SAMPLE_COUNT)` turned into a `sample_mask`) was itself wrong —
        /// see `disabled_layer.wgsl`'s `fs_composite_msaa` doc for why —
        /// and is replaced here by reading the *raw* MSAA attachment
        /// directly, per sample, never resolving at all.
        ///
        /// This test pins the review's own scenario precisely: the layer's
        /// geometry genuinely covers only samples 2 and 3 of this pixel
        /// (built via [`draw_touching_only_samples_two_and_three`], not
        /// inferred from a resolved alpha), and a *later* draw — standing
        /// in for some other, unrelated primitive sharing this exact pixel
        /// — then covers those same two samples again, overwriting
        /// whatever the composite left there. A correct composite must
        /// have touched *exactly* samples 2 and 3 (same ones the layer's
        /// own geometry reached), so after the later draw overwrites them,
        /// none of the disabled composite's own color survives anywhere —
        /// samples 0/1 were never touched by the composite (the layer
        /// never reached them), and samples 2/3 are overwritten again.
        ///
        /// Round 3's bug (and any implementation that infers *how many*
        /// samples to touch without knowing *which* ones the layer's own
        /// geometry hit) instead picks the low-index samples 0/1 — this
        /// test's own `covered = round(0.5 * 4) = 2` means `(1u <<
        /// 2u) - 1u` covers exactly samples 0 and 1 — so the composite
        /// color lands on 0/1 (never touched by the later draw) while 2/3
        /// end up holding the later draw's own color: the disabled color
        /// then *does* survive to the final resolve, on the wrong samples.
        #[test]
        fn composite_preserves_msaa_samples_at_partial_layer_coverage() {
            let size = 32u32;
            let sample_count = 4u32;
            let host = host(size, size);
            let format = host.format();

            // Backdrop: solid black, matching
            // `composite_matches_the_hand_derived_group_opacity_formula`'s
            // own hand-derivation (a half-alpha white layer over black
            // composites to byte ≈28 per channel) — reused below as "the
            // disabled color" to check does *not* survive.
            host.clear(wgpu::Color {
                r: 0.0,
                g: 0.0,
                b: 0.0,
                a: 1.0,
            });

            let compositor =
                DisabledLayerCompositor::new(host.device(), format, size, size, sample_count);
            // The layer's own geometry covers only samples 2 and 3 of every
            // pixel — built directly, not inferred from a resolved alpha.
            draw_touching_only_samples_two_and_three(
                host.device(),
                host.queue(),
                format,
                compositor
                    .layer_msaa_view()
                    .expect("sample_count > 1 must build a layer_msaa_view"),
                sample_count,
                [0.5, 0.5, 0.5, 0.5],
                false,
            );

            // The live attachment this disabled widget's composite draws
            // into — a solid, distinctive green standing in for "whatever
            // was already there", on every sample, before this widget's
            // own composite runs.
            let draw_texture = host.device().create_texture(&wgpu::TextureDescriptor {
                label: Some("disabled_layer MSAA partial-coverage test draw attachment"),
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
            let draw_view = draw_texture.create_view(&wgpu::TextureViewDescriptor::default());
            clear_view(
                host.device(),
                host.queue(),
                &draw_view,
                wgpu::Color {
                    r: 0.0,
                    g: 1.0,
                    b: 0.0,
                    a: 1.0,
                },
            );

            let mut encoder =
                host.device()
                    .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                        label: Some("disabled_layer MSAA partial-coverage test composite encoder"),
                    });
            compositor.composite(
                host.device(),
                &mut encoder,
                host.texture(),
                &draw_view,
                None,
                (0, 0, size, size),
            );
            host.queue().submit(Some(encoder.finish()));

            // The "later draw": some other, unrelated primitive that
            // happens to cover exactly the same two samples the disabled
            // layer's own geometry did — standing in for the review's "a
            // later [draw] covers only some of those samples". Loads
            // (never clears) the existing attachment, so samples 0/1 stay
            // exactly as the composite above left them.
            draw_touching_only_samples_two_and_three(
                host.device(),
                host.queue(),
                format,
                &draw_view,
                sample_count,
                [1.0, 0.0, 1.0, 1.0],
                true,
            );

            let after = resolve_and_read(host.device(), host.queue(), &draw_view, format, size);

            // Correct: samples 0/1 are still the original green (the
            // composite never touched them; neither did the later draw),
            // samples 2/3 are the later draw's magenta (it overwrote
            // whatever the composite put there) — resolved average ≈
            // (127, 127, 127), and critically, nowhere near the disabled
            // color's own ≈28 on any channel. A composite that instead
            // wrote the disabled color onto samples 0/1 (round 3's own
            // bug: it always picks the *low* bits of its mask, regardless
            // of which samples the layer's geometry actually covers) would
            // leave the disabled color sitting on 0/1 since the later draw
            // never reaches them, giving a resolved G channel near 14 —
            // clearly outside this tolerance.
            let expected = [127i32, 127i32, 127i32];
            let tolerance = 12i32;
            for (channel, (got, name)) in [after[0], after[1], after[2]]
                .into_iter()
                .zip(["R", "G", "B"])
                .enumerate()
            {
                let diff = (got as i32 - expected[channel]).abs();
                assert!(
                    diff <= tolerance,
                    "{name} channel {got} should land within {tolerance} of {} — no \
                     trace of the disabled composite's own ≈28 color must survive \
                     once a later draw overwrites exactly the samples the layer's \
                     own geometry covered; got {after:?}. A composite that instead \
                     wrote the disabled color onto samples the layer's geometry \
                     never touched would leave it stranded where the later draw \
                     can't reach it.",
                    expected[channel]
                );
            }
        }
    }
}
