//! Offscreen-layer-compositing GPU resources behind `Primitive::PushLayer`/
//! `Primitive::PopLayer` (#533) — see this module's own doc comment in
//! `render::mod`'s `mod disabled_layer;` declaration, and
//! `disabled_layer_1x.wgsl`/`disabled_layer_msaa.wgsl`'s own top docs, for
//! the full "why" and the composite math. This file owns only the GPU resources and the final composite
//! draw; rendering the layer's own children into [`DisabledLayerCompositor::layer_view`]
//! happens in [`super::Renderer::render`]'s own dispatch loop, via the
//! ordinary [`super::draw_pass_segment`] every other lane already uses —
//! the exact same shape [`super::backdrop::BackdropBlur`] follows for its
//! own pass 2 (composite only; pass 1's blur has no analog here).

use super::buffer_init::BufferInit as _;
use bytemuck::{Pod, Zeroable};

/// A scissor rect's own top-left corner, uploaded as a tiny per-call uniform
/// — see `disabled_layer_msaa.wgsl`'s own `ScissorOrigin` doc for why both the
/// backdrop-copy pass and the main MSAA composite pass need it. A *fresh*
/// buffer every call (#533 review round 5 advisor note): reusing one buffer
/// and `queue.write_buffer`-ing a new origin into it per call would be a
/// trap — every write lands before the encoder actually executes, so every
/// composite recorded into the same encoder would see only the *last*
/// write's origin, not its own.
#[repr(C)]
#[derive(Debug, Clone, Copy, Pod, Zeroable)]
struct ScissorOrigin {
    x: u32,
    y: u32,
    opacity: f32,
    unorm_scale: f32,
}

/// The MSAA backdrop snapshot's own scratch texture, grown (never shrunk)
/// to the largest scissor seen — see [`DisabledLayerCompositor::ensure_backdrop_snapshot`]'s
/// own doc. Only the view is kept (never the raw `wgpu::Texture` itself —
/// mirrors [`Self::layer_msaa_view`]'s own shape): nothing here ever needs
/// to address this texture by `wgpu::Texture` handle (unlike the 1x
/// `backdrop_snapshot`, a `copy_texture_to_texture` destination), only by
/// view, and a `TextureView` keeps its own backing texture alive.
#[derive(Debug)]
struct BackdropSnapshotMsaa {
    view: wgpu::TextureView,
    width: u32,
    height: u32,
}

/// The pipelines of a [`DisabledLayerCompositor`]. Clones are handles on the
/// same GPU objects.
#[derive(Debug, Clone)]
pub(super) struct DisabledLayerPipelines {
    format: wgpu::TextureFormat,
    sample_count: u32,
    composite_pipeline: wgpu::RenderPipeline,
    bind_group_layout: wgpu::BindGroupLayout,
    backdrop_copy_pipeline: Option<wgpu::RenderPipeline>,
    backdrop_copy_bind_group_layout: Option<wgpu::BindGroupLayout>,
    sampler: wgpu::Sampler,
}

/// Real offscreen-layer-compositing GPU resources (#533). See this module's
/// own doc.
#[derive(Debug)]
pub(crate) struct DisabledLayerCompositor {
    format: wgpu::TextureFormat,
    composite_pipeline: wgpu::RenderPipeline,
    /// Either [`disabled_layer_1x.wgsl`]'s `fs_composite_1x`-compatible layout
    /// (binds `layer_tex`/`backdrop_tex`/`tex_sampler`) or its
    /// `fs_composite_msaa`-compatible one (binds `layer_tex_ms`/
    /// `backdrop_tex_ms`/`composite_origin`) — never both, chosen once in
    /// `new` from `sample_count`, which never changes after construction
    /// (see `Self::sample_count`'s own doc). [`Self::composite`] must build
    /// its one bind group to match whichever this is.
    bind_group_layout: wgpu::BindGroupLayout,
    /// The backdrop-snapshot *copy* pass's own pipeline/layout (#533 review
    /// round 5) — `Some` only when `sample_count > 1`; the 1x path still
    /// snapshots via a plain `copy_texture_to_texture` instead (no draw
    /// needed, see [`Self::composite`]'s own doc). Built eagerly in `new`
    /// alongside `composite_pipeline` even though the *textures* it draws
    /// into are lazy — a pipeline/shader-module build is a one-time,
    /// resource-light cost, not a per-window memory one, and deferring it
    /// would add a shader-compile hitch on whichever frame first disables a
    /// widget instead of paying it once at startup.
    backdrop_copy_pipeline: Option<wgpu::RenderPipeline>,
    backdrop_copy_bind_group_layout: Option<wgpu::BindGroupLayout>,
    sampler: wgpu::Sampler,
    /// Transparent scratch target the layer's own children (ordinary
    /// `Triangles`/`Image`/`Shadow`/`Slug` draws, at their real *enabled*
    /// colors) render into — same size as the main intermediate, like
    /// [`super::backdrop::BackdropBlur`]'s own scratch, so no coordinate
    /// remapping is needed: a widget's `rect` means the same NDC position
    /// here as it does in the real target.
    ///
    /// #533 review round 5 (Finding 3): lazy, built by
    /// [`Self::ensure_layer_target`] on first use rather than eagerly in
    /// `new`/`resize` — every native renderer used to pay for this (and
    /// [`Self::backdrop_snapshot`]) at startup regardless of whether any
    /// widget is ever disabled. `Some` only when `sample_count <= 1`
    /// (mirrors [`Self::layer_msaa_view`]'s own mutual exclusion) — never
    /// allocated at all under MSAA, since nothing reads it there (see
    /// `fs_composite_msaa`'s own doc: it reads [`Self::layer_msaa_view`]
    /// directly, never a resolve of it).
    layer_view: Option<wgpu::TextureView>,
    /// Multisampled attachment the layer's children render into when the
    /// main UI pass itself is multisampled — must match
    /// [`super::Renderer`]'s own `sample_count`, since the SAME
    /// `ui_pipeline`/`image_pipeline`/`shadow_pipeline` (built once at that
    /// sample count) draw into it. `Some` only when `sample_count > 1`,
    /// lazy on first use exactly like [`Self::layer_view`] — see that
    /// field's own doc.
    layer_msaa_view: Option<wgpu::TextureView>,
    /// Snapshot of whatever was already painted into the main intermediate
    /// before a `PopLayer`'s composite draw runs — a plain copy
    /// (`copy_texture_to_texture`), not a live sample, because the
    /// composite draw must simultaneously *write* that same region of the
    /// main intermediate; a still-open pass can't read and write one
    /// texture at once. `TEXTURE_BINDING | COPY_DST` only — never rendered
    /// into directly. `Some` only when `sample_count <= 1`; lazy, built by
    /// [`Self::ensure_backdrop_snapshot`] on first use (see [`Self::layer_view`]'s
    /// own doc for why).
    backdrop_snapshot: Option<(wgpu::Texture, wgpu::TextureView)>,
    /// The MSAA counterpart of [`Self::backdrop_snapshot`] — `Some` only
    /// when `sample_count > 1`. Unlike the 1x snapshot (always the full
    /// window size, matching `source`), this is sized to the *scissor*,
    /// grown (never shrunk) on demand by [`Self::ensure_backdrop_snapshot`]:
    /// a full-window multisampled snapshot would, at 4x MSAA and 4K,
    /// outweigh even the three full-window textures Finding 3 itself
    /// flagged — trading one oversized-allocation finding for a bigger one.
    backdrop_snapshot_msaa: Option<BackdropSnapshotMsaa>,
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
        let pipelines = DisabledLayerPipelines::new(
            device,
            format,
            sample_count,
            DisabledLayerPipelines::sampler(device),
        );
        Self::from_pipelines(&pipelines, width, height)
    }

    /// One target's textures over `pipelines`. Nothing is allocated yet.
    pub(super) fn from_pipelines(
        pipelines: &DisabledLayerPipelines,
        width: u32,
        height: u32,
    ) -> Self {
        let (width, height) = (width.max(1), height.max(1));

        Self {
            format: pipelines.format,
            composite_pipeline: pipelines.composite_pipeline.clone(),
            bind_group_layout: pipelines.bind_group_layout.clone(),
            backdrop_copy_pipeline: pipelines.backdrop_copy_pipeline.clone(),
            backdrop_copy_bind_group_layout: pipelines.backdrop_copy_bind_group_layout.clone(),
            sampler: pipelines.sampler.clone(),
            layer_view: None,
            layer_msaa_view: None,
            backdrop_snapshot: None,
            backdrop_snapshot_msaa: None,
            width,
            height,
            sample_count: pipelines.sample_count,
        }
    }
}

impl DisabledLayerPipelines {
    pub(super) fn sampler(device: &wgpu::Device) -> wgpu::Sampler {
        device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("mikui-graphics Disabled Layer Sampler"),
            address_mode_u: wgpu::AddressMode::ClampToEdge,
            address_mode_v: wgpu::AddressMode::ClampToEdge,
            address_mode_w: wgpu::AddressMode::ClampToEdge,
            mag_filter: wgpu::FilterMode::Nearest,
            min_filter: wgpu::FilterMode::Nearest,
            mipmap_filter: wgpu::MipmapFilterMode::Nearest,
            ..Default::default()
        })
    }

    pub(super) fn new(
        device: &wgpu::Device,
        format: wgpu::TextureFormat,
        sample_count: u32,
        sampler: wgpu::Sampler,
    ) -> Self {
        // #533 review round 6: two *separate* shader modules, not two entry
        // points in one (which is what these were through round 5) — only
        // the one matching `sample_count` is ever created. `naga`/
        // `wgpu-core` validate a whole module, every entry point in it,
        // against the device's capabilities at `create_shader_module` time,
        // before any pipeline picks one entry point out of it. The MSAA
        // module's two entry points both declare `@builtin(sample_index)`,
        // which needs the adapter's `MULTISAMPLED_SHADING` downlevel flag
        // (see `disabled_layer_msaa.wgsl`'s own top doc) — building one
        // module containing both the 1x and MSAA entry points unconditionally
        // meant creating *that* module could fail validation outright on an
        // adapter lacking the capability, refusing to start the native
        // renderer even when `sample_count <= 1` (no MSAA in use at all) or
        // the scene had no disabled widget in it. `Renderer::new` already
        // forces `sample_count` to `1` for such an adapter (see
        // `pick_sample_count`'s own doc), so this module choice and that
        // one agree by construction: this branch never needs to handle
        // "MSAA requested but unsupported" as a case of its own.
        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some(if sample_count <= 1 {
                "mikui-graphics Disabled Layer Shader (1x)"
            } else {
                "mikui-graphics Disabled Layer Shader (MSAA)"
            }),
            source: wgpu::ShaderSource::Wgsl(
                if sample_count <= 1 {
                    include_str!("disabled_layer_1x.wgsl")
                } else {
                    include_str!("disabled_layer_msaa.wgsl")
                }
                .into(),
            ),
        });
        // Which of the two modules' entry points this instance uses is
        // fixed forever at construction, by `sample_count` — never a
        // per-draw choice — so only the one matching bind group
        // layout/entry point is ever built, not both. See
        // `fs_composite_msaa`'s own doc for why the MSAA case needs a
        // structurally different binding (the *raw*, unresolved attachment,
        // read with `textureLoad`, not `textureSample`) rather than just a
        // different shader body against the same bindings.
        let bind_group_layout = if sample_count <= 1 {
            device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
                label: Some("mikui-graphics Disabled Layer Bind Group Layout (1x)"),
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
                        binding: 5,
                        visibility: wgpu::ShaderStages::FRAGMENT,
                        ty: wgpu::BindingType::Buffer {
                            ty: wgpu::BufferBindingType::Uniform,
                            has_dynamic_offset: false,
                            min_binding_size: None,
                        },
                        count: None,
                    },
                ],
            })
        } else {
            device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
                label: Some("mikui-graphics Disabled Layer Bind Group Layout (MSAA)"),
                // #533 review round 5: bindings 1 (resolved `backdrop_tex`)
                // and 2 (`tex_sampler`) dropped from this layout —
                // `fs_composite_msaa` no longer references either; the
                // backdrop is now read per-sample through binding 4
                // instead (see this file's own doc below).
                entries: &[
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
                    // #533 review round 5: the per-sample backdrop snapshot
                    // (`backdrop_tex_ms`) and the scissor origin uniform it's
                    // read through — see `disabled_layer_msaa.wgsl`'s own doc.
                    wgpu::BindGroupLayoutEntry {
                        binding: 4,
                        visibility: wgpu::ShaderStages::FRAGMENT,
                        ty: wgpu::BindingType::Texture {
                            sample_type: wgpu::TextureSampleType::Float { filterable: false },
                            view_dimension: wgpu::TextureViewDimension::D2,
                            multisampled: true,
                        },
                        count: None,
                    },
                    wgpu::BindGroupLayoutEntry {
                        binding: 5,
                        visibility: wgpu::ShaderStages::FRAGMENT,
                        ty: wgpu::BindingType::Buffer {
                            ty: wgpu::BufferBindingType::Uniform,
                            has_dynamic_offset: false,
                            min_binding_size: None,
                        },
                        count: None,
                    },
                ],
            })
        };
        let layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("mikui-graphics Disabled Layer Pipeline Layout"),
            bind_group_layouts: &[Some(&bind_group_layout)],
            immediate_size: 0,
        });
        let composite_pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("mikui-graphics Disabled Layer Composite Pipeline"),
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
                    // (`disabled_layer_1x.wgsl`/`disabled_layer_msaa.wgsl`'s own doc) — it must replace
                    // the destination, never blend over it.
                    blend: None,
                    write_mask: wgpu::ColorWrites::ALL,
                })],
            }),
            multiview_mask: None,
            cache: None,
        });
        // #533 review round 5: the backdrop-copy pass's own pipeline/layout
        // — only meaningful under MSAA (the 1x path still snapshots via a
        // plain `copy_texture_to_texture`, see `Self::composite`'s own
        // doc). Built here, eagerly, alongside `composite_pipeline` — see
        // this struct's own `backdrop_copy_pipeline` field doc for why that
        // doesn't conflict with Finding 3's "allocate lazily" ask, which is
        // about the (memory-heavy) *textures*, not the (cheap, one-time)
        // pipelines.
        let (backdrop_copy_pipeline, backdrop_copy_bind_group_layout) = if sample_count <= 1 {
            (None, None)
        } else {
            let copy_bind_group_layout =
                device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
                    label: Some("mikui-graphics Disabled Layer Backdrop Copy Bind Group Layout"),
                    entries: &[
                        wgpu::BindGroupLayoutEntry {
                            binding: 6,
                            visibility: wgpu::ShaderStages::FRAGMENT,
                            ty: wgpu::BindingType::Texture {
                                sample_type: wgpu::TextureSampleType::Float { filterable: false },
                                view_dimension: wgpu::TextureViewDimension::D2,
                                multisampled: true,
                            },
                            count: None,
                        },
                        wgpu::BindGroupLayoutEntry {
                            binding: 7,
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
            let copy_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
                label: Some("mikui-graphics Disabled Layer Backdrop Copy Pipeline Layout"),
                bind_group_layouts: &[Some(&copy_bind_group_layout)],
                immediate_size: 0,
            });
            let copy_pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some("mikui-graphics Disabled Layer Backdrop Copy Pipeline"),
                layout: Some(&copy_layout),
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
                    entry_point: Some("fs_copy_backdrop_sample"),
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
            (Some(copy_pipeline), Some(copy_bind_group_layout))
        };
        Self {
            format,
            sample_count,
            composite_pipeline,
            bind_group_layout,
            backdrop_copy_pipeline,
            backdrop_copy_bind_group_layout,
            sampler,
        }
    }
}

impl DisabledLayerCompositor {
    /// Drop every lazily-allocated scratch texture so the next
    /// [`Self::ensure_layer_target`]/[`Self::ensure_backdrop_snapshot`]
    /// rebuilds them at the new size — no-op (keeps whatever is already
    /// allocated) if the (clamped) size is unchanged. Unlike the pre-round-5
    /// shape, this never reallocates eagerly: a resize while no disabled
    /// widget exists on screen now costs nothing beyond this check, mirrors
    /// [`super::backdrop::BackdropBlur::resize`] only in spirit.
    pub(crate) fn resize(&mut self, device: &wgpu::Device, width: u32, height: u32) {
        let _ = device;
        let (width, height) = (width.max(1), height.max(1));
        if width == self.width && height == self.height {
            return;
        }
        self.layer_view = None;
        self.layer_msaa_view = None;
        self.backdrop_snapshot = None;
        self.backdrop_snapshot_msaa = None;
        self.width = width;
        self.height = height;
    }

    /// Build whichever of [`Self::layer_view`]/[`Self::layer_msaa_view`]
    /// matches `sample_count`, if it doesn't already exist at the current
    /// size — called once per frame right before either is read, from the
    /// dispatch loop's own `PushLayer` handling (#533 review round 5,
    /// Finding 3): building this (and [`Self::ensure_backdrop_snapshot`])
    /// only when a disabled widget's layer span is actually encountered is
    /// what makes these scratch textures pay nothing on every other frame,
    /// and nothing at all for a window that never disables anything.
    pub(crate) fn ensure_layer_target(&mut self, device: &wgpu::Device) {
        if self.sample_count <= 1 {
            if self.layer_view.is_none() {
                self.layer_view = Some(create_layer_view(
                    device,
                    self.format,
                    self.width,
                    self.height,
                ));
            }
        } else if self.layer_msaa_view.is_none() {
            self.layer_msaa_view = create_layer_msaa_view(
                device,
                self.format,
                self.width,
                self.height,
                self.sample_count,
            );
        }
    }

    /// Build or grow whichever of [`Self::backdrop_snapshot`]/
    /// [`Self::backdrop_snapshot_msaa`] matches `sample_count`, sized to
    /// cover at least `scissor`'s own width/height — called once per
    /// `PushLayer` span, right before [`Self::composite`], from the
    /// dispatch loop (#533 review round 5, Finding 3's lazy-allocation ask,
    /// combined with the advisor's "size the MSAA snapshot to the scissor,
    /// not the window" note — see [`Self::backdrop_snapshot_msaa`]'s own
    /// field doc for why). The MSAA snapshot only *grows*, never shrinks,
    /// across calls within one `DisabledLayerCompositor`'s lifetime — a
    /// later, smaller widget reuses whatever a previous, bigger one already
    /// allocated rather than reallocating down and back up again; see
    /// `fs_copy_backdrop_sample`'s own doc for why an oversized destination
    /// is harmless.
    pub(crate) fn ensure_backdrop_snapshot(
        &mut self,
        device: &wgpu::Device,
        scissor: (u32, u32, u32, u32),
    ) {
        let (_, _, width, height) = scissor;
        if self.sample_count <= 1 {
            if self.backdrop_snapshot.is_none() {
                self.backdrop_snapshot = Some(create_backdrop_snapshot(
                    device,
                    self.format,
                    self.width,
                    self.height,
                ));
            }
            return;
        }
        let needed_width = width.max(1);
        let needed_height = height.max(1);
        let grow = match &self.backdrop_snapshot_msaa {
            Some(existing) => existing.width < needed_width || existing.height < needed_height,
            None => true,
        };
        if grow {
            let new_width = self
                .backdrop_snapshot_msaa
                .as_ref()
                .map_or(0, |existing| existing.width)
                .max(needed_width);
            let new_height = self
                .backdrop_snapshot_msaa
                .as_ref()
                .map_or(0, |existing| existing.height)
                .max(needed_height);
            let view = create_backdrop_snapshot_msaa(
                device,
                self.format,
                new_width,
                new_height,
                self.sample_count,
            );
            self.backdrop_snapshot_msaa = Some(BackdropSnapshotMsaa {
                view,
                width: new_width,
                height: new_height,
            });
        }
    }

    /// The scratch layer a `PushLayer`/`PopLayer` span's own children
    /// render into, in place of the real target — see this struct's own
    /// `layer_view` field doc. `None` until [`Self::ensure_layer_target`]
    /// has built it (always `None` under MSAA — see that field's own doc).
    pub(crate) fn layer_view(&self) -> Option<&wgpu::TextureView> {
        self.layer_view.as_ref()
    }

    /// The MSAA attachment [`Self::layer_view`]'s own draws resolve from,
    /// when the main UI pass is itself multisampled — see this struct's
    /// own `layer_msaa_view` field doc. `None` until
    /// [`Self::ensure_layer_target`] has built it.
    pub(crate) fn layer_msaa_view(&self) -> Option<&wgpu::TextureView> {
        self.layer_msaa_view.as_ref()
    }

    /// Composite [`Self::layer_view`]/[`Self::layer_msaa_view`] — already
    /// holding the layer's own children at their real *enabled* colors,
    /// premultiplied by construction (see `disabled_layer_1x.wgsl`/
    /// `disabled_layer_msaa.wgsl`'s own docs)
    /// — over whatever `draw_target` already holds, writing the result
    /// back into it, scissored
    /// to `scissor`. The caller must have already called
    /// [`Self::ensure_layer_target`] and [`Self::ensure_backdrop_snapshot`]
    /// (with this same `scissor`) — this panics otherwise.
    ///
    /// **1x path**: `source` is the *texture* backing `draw_target`'s own
    /// view (`copy_texture_to_texture` needs a `&wgpu::Texture` to address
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
    /// **MSAA path** (#533 review round 5): the same "can't read and write
    /// one texture inside one open pass" constraint applies, but
    /// `copy_texture_to_texture` cannot be used at all here — `wgpu-core`'s
    /// own copy validation (`validate_texture_copy_range`) requires an
    /// exact, full-size copy for any multisampled texture, forbidding the
    /// partial-rect copy this scissor-scoped snapshot needs. Snapshotted
    /// instead via a scissored, sample-indexed *draw* (`fs_copy_backdrop_sample`)
    /// into [`Self::backdrop_snapshot_msaa`], reading `draw_target` itself
    /// as the source — its own underlying texture must carry
    /// `TEXTURE_BINDING` for that bind group to be valid (production:
    /// `super::create_msaa_color_view`; tests: every MSAA attachment this
    /// module's own test helpers build). `source` is unused on this path
    /// (kept as one parameter for both paths, mirroring
    /// `BackdropBlur::composite`'s own shape).
    ///
    /// Call between render passes. Use the same live color attachment as the
    /// surrounding UI segments. Under MSAA, passes that sample the single-sample
    /// intermediate resolve it when needed.
    pub(crate) fn composite(
        &self,
        device: &wgpu::Device,
        encoder: &mut wgpu::CommandEncoder,
        source: &wgpu::Texture,
        draw_target: &wgpu::TextureView,
        scissor: (u32, u32, u32, u32),
        opacity: f32,
    ) {
        let (x, y, width, height) = scissor;
        let origin = ScissorOrigin {
            x,
            y,
            opacity,
            unorm_scale: match self.format {
                wgpu::TextureFormat::Rgba8Unorm | wgpu::TextureFormat::Bgra8Unorm => 255.0,
                _ => 0.0,
            },
        };

        if self.sample_count <= 1 {
            // #533 review round 3: the composite draw below only ever
            // *reads* `backdrop_snapshot` through `scissor`'s own GPU
            // scissor rect (`pass.set_scissor_rect` below uses this exact
            // tuple), so only that rect needs a real snapshot — copying the
            // whole target was pure waste scaling with viewport size, not
            // widget size (e.g. ten small disabled buttons on a 3840x2160
            // RGBA8 target: ~316 MiB of full-framebuffer copies a frame for
            // backdrop snapshots that are each read back through a scissor
            // a tiny fraction of that size).
            let backdrop_snapshot = self
                .backdrop_snapshot
                .as_ref()
                .expect("ensure_backdrop_snapshot must be called before composite (1x path)");
            encoder.copy_texture_to_texture(
                wgpu::TexelCopyTextureInfo {
                    texture: source,
                    mip_level: 0,
                    origin: wgpu::Origin3d { x, y, z: 0 },
                    aspect: wgpu::TextureAspect::All,
                },
                wgpu::TexelCopyTextureInfo {
                    texture: &backdrop_snapshot.0,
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
        } else {
            // #533 review round 5: scissored, sample-indexed draw-copy from
            // the *live* `draw_target` into our own per-sample snapshot —
            // see this function's own doc and `fs_copy_backdrop_sample`'s
            // for why a draw replaces `copy_texture_to_texture` here.
            let snapshot = self
                .backdrop_snapshot_msaa
                .as_ref()
                .expect("ensure_backdrop_snapshot must be called before composite (MSAA path)");
            let copy_origin_buffer = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
                label: Some("mikui-graphics Disabled Layer Backdrop Copy Origin"),
                contents: bytemuck::bytes_of(&origin),
                usage: wgpu::BufferUsages::UNIFORM,
            });
            let copy_bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("mikui-graphics Disabled Layer Backdrop Copy Bind Group"),
                layout: self
                    .backdrop_copy_bind_group_layout
                    .as_ref()
                    .expect("sample_count > 1 must have a backdrop copy bind group layout"),
                entries: &[
                    wgpu::BindGroupEntry {
                        binding: 6,
                        resource: wgpu::BindingResource::TextureView(draw_target),
                    },
                    wgpu::BindGroupEntry {
                        binding: 7,
                        resource: copy_origin_buffer.as_entire_binding(),
                    },
                ],
            });
            let mut copy_pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("mikui-graphics Disabled Layer Backdrop Copy Pass"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &snapshot.view,
                    depth_slice: None,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT),
                        store: wgpu::StoreOp::Store,
                    },
                })],
                depth_stencil_attachment: None,
                timestamp_writes: None,
                occlusion_query_set: None,
                multiview_mask: None,
            });
            copy_pass.set_pipeline(
                self.backdrop_copy_pipeline
                    .as_ref()
                    .expect("sample_count > 1 must have a backdrop copy pipeline"),
            );
            copy_pass.set_bind_group(0, &copy_bind_group, &[]);
            // #533 review round 5: scissored to this widget's own
            // `(0, 0, width, height)` — never the snapshot's own full
            // allocated size, which `ensure_backdrop_snapshot`'s "grow,
            // never shrink" policy may have left larger than this call
            // needs — so every `copy_origin + local` lookup below stays
            // inside `draw_target`'s own valid bounds.
            copy_pass.set_scissor_rect(0, 0, width, height);
            copy_pass.draw(0..3, 0..1);
        }

        // #533 review round 4: the MSAA path binds the *raw* multisampled
        // `layer_msaa_view` at binding 3 (never binding 0 — that slot
        // doesn't even exist in the MSAA bind group layout) so
        // `fs_composite_msaa` can `textureLoad` each sample's own real,
        // unresolved value instead of reading one resolved-and-rounded
        // average; see that function's own doc for why round 3's approach
        // (deriving a sample count from the resolved alpha) was wrong.
        // #533 review round 5: the backdrop is now read the same way, per
        // sample, through `backdrop_tex_ms` — see this function's own doc.
        let composite_origin_buffer =
            device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
                label: Some("mikui-graphics Disabled Layer Composite Parameters"),
                contents: bytemuck::bytes_of(&origin),
                usage: wgpu::BufferUsages::UNIFORM,
            });
        let entries: Vec<wgpu::BindGroupEntry<'_>> = if self.sample_count <= 1 {
            let backdrop_snapshot = self
                .backdrop_snapshot
                .as_ref()
                .expect("ensure_backdrop_snapshot must be called before composite (1x path)");
            vec![
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: wgpu::BindingResource::TextureView(
                        self.layer_view.as_ref().expect(
                            "ensure_layer_target must be called before composite (1x path)",
                        ),
                    ),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::TextureView(&backdrop_snapshot.1),
                },
                wgpu::BindGroupEntry {
                    binding: 2,
                    resource: wgpu::BindingResource::Sampler(&self.sampler),
                },
                wgpu::BindGroupEntry {
                    binding: 5,
                    resource: composite_origin_buffer.as_entire_binding(),
                },
            ]
        } else {
            let snapshot = self
                .backdrop_snapshot_msaa
                .as_ref()
                .expect("ensure_backdrop_snapshot must be called before composite (MSAA path)");
            vec![
                wgpu::BindGroupEntry {
                    binding: 3,
                    resource: wgpu::BindingResource::TextureView(
                        self.layer_msaa_view.as_ref().expect(
                            "ensure_layer_target must be called before composite (MSAA path)",
                        ),
                    ),
                },
                wgpu::BindGroupEntry {
                    binding: 4,
                    resource: wgpu::BindingResource::TextureView(&snapshot.view),
                },
                wgpu::BindGroupEntry {
                    binding: 5,
                    resource: composite_origin_buffer.as_entire_binding(),
                },
            ]
        };
        let bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("mikui-graphics Disabled Layer Composite Bind Group"),
            layout: &self.bind_group_layout,
            entries: &entries,
        });

        let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("mikui-graphics Disabled Layer Composite Pass"),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: draw_target,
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
        label: Some("mikui-graphics Disabled Layer Scratch"),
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
        label: Some("mikui-graphics Disabled Layer MSAA Scratch"),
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
        label: Some("mikui-graphics Disabled Layer Backdrop Snapshot"),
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

/// The MSAA counterpart of [`create_backdrop_snapshot`] (#533 review round
/// 5) — multisampled at `sample_count`, and `RENDER_ATTACHMENT |
/// TEXTURE_BINDING` rather than `COPY_DST`, since this is filled by a draw
/// (`fs_copy_backdrop_sample`) rather than `copy_texture_to_texture` (see
/// `DisabledLayerCompositor::composite`'s own doc for why), then read back
/// by `fs_composite_msaa` as `texture_multisampled_2d`.
fn create_backdrop_snapshot_msaa(
    device: &wgpu::Device,
    format: wgpu::TextureFormat,
    width: u32,
    height: u32,
    sample_count: u32,
) -> wgpu::TextureView {
    let texture = device.create_texture(&wgpu::TextureDescriptor {
        label: Some("mikui-graphics Disabled Layer Backdrop Snapshot (MSAA)"),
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
    texture.create_view(&wgpu::TextureViewDescriptor::default())
}

#[cfg(test)]
mod tests {
    #[test]
    fn disabled_layer_1x_wgsl_parses_and_validates() {
        use wgpu::naga;
        let module = naga::front::wgsl::parse_str(include_str!("disabled_layer_1x.wgsl"))
            .expect("disabled_layer_1x.wgsl must parse");
        let mut validator = naga::valid::Validator::new(
            naga::valid::ValidationFlags::all(),
            naga::valid::Capabilities::all(),
        );
        validator
            .validate(&module)
            .expect("disabled_layer_1x.wgsl must pass naga validation");
    }

    #[test]
    fn disabled_layer_msaa_wgsl_parses_and_validates() {
        use wgpu::naga;
        let module = naga::front::wgsl::parse_str(include_str!("disabled_layer_msaa.wgsl"))
            .expect("disabled_layer_msaa.wgsl must parse");
        let mut validator = naga::valid::Validator::new(
            naga::valid::ValidationFlags::all(),
            naga::valid::Capabilities::all(),
        );
        validator
            .validate(&module)
            .expect("disabled_layer_msaa.wgsl must pass naga validation");
    }

    /// #533 review round 6: the whole point of splitting the MSAA entry
    /// points into their own module is that an adapter lacking
    /// `wgpu::DownlevelFlags::MULTISAMPLED_SHADING` (which `wgpu-core`'s own
    /// `wgpu-naga-bridge` crate maps straight onto
    /// `naga::valid::Capabilities::MULTISAMPLED_SHADING` — confirmed by
    /// reading that crate's `features_to_naga_capabilities`) can still
    /// create `disabled_layer_1x.wgsl` even though it can never create
    /// `disabled_layer_msaa.wgsl`. This test proves both halves of that
    /// claim directly against the real `naga` validator, rather than
    /// trusting the reasoning: without the capability, the MSAA module
    /// must fail and the 1x module must still succeed; with it (every
    /// other test above already covers this case, but asserting it here
    /// too keeps this one test self-contained), the MSAA module succeeds
    /// as well. If this test ever started passing with a monolithic
    /// single-module shader, that would mean the module split had been
    /// silently reverted — which is exactly the regression this guards.
    #[test]
    fn disabled_layer_msaa_wgsl_needs_multisampled_shading_but_1x_wgsl_does_not() {
        use wgpu::naga;
        let without_sample_rate_shading =
            naga::valid::Capabilities::all() - naga::valid::Capabilities::MULTISAMPLED_SHADING;

        let msaa_module = naga::front::wgsl::parse_str(include_str!("disabled_layer_msaa.wgsl"))
            .expect("disabled_layer_msaa.wgsl must parse");
        assert!(
            naga::valid::Validator::new(
                naga::valid::ValidationFlags::all(),
                without_sample_rate_shading
            )
            .validate(&msaa_module)
            .is_err(),
            "disabled_layer_msaa.wgsl declares @builtin(sample_index) and must be rejected \
             without MULTISAMPLED_SHADING — if this passes, the test itself is vacuous"
        );
        assert!(
            naga::valid::Validator::new(
                naga::valid::ValidationFlags::all(),
                naga::valid::Capabilities::all()
            )
            .validate(&msaa_module)
            .is_ok(),
            "disabled_layer_msaa.wgsl must still validate with the full capability set"
        );

        let the_1x_module = naga::front::wgsl::parse_str(include_str!("disabled_layer_1x.wgsl"))
            .expect("disabled_layer_1x.wgsl must parse");
        assert!(
            naga::valid::Validator::new(
                naga::valid::ValidationFlags::all(),
                without_sample_rate_shading
            )
            .validate(&the_1x_module)
            .is_ok(),
            "disabled_layer_1x.wgsl must validate even without MULTISAMPLED_SHADING — this is \
             the whole point of the round 6 module split (#533 review round 6, Finding 1)"
        );
    }

    #[cfg(feature = "gpu-tests")]
    mod gpu {
        use super::super::DisabledLayerCompositor;
        use crate::render::offscreen::OffscreenRenderer;

        fn host(width: u32, height: u32) -> OffscreenRenderer {
            if cfg!(target_os = "macos") {
                OffscreenRenderer::with_backends(wgpu::Backends::METAL, width, height)
            } else {
                OffscreenRenderer::new(width, height)
            }
            .expect("offscreen disabled-layer tests need an adapter and device")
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
        /// see `disabled_layer_1x.wgsl`'s own doc). This test pins that
        /// value: a half-alpha white layer (premultiplied `{0.5, 0.5,
        /// 0.5, 0.5}`, the shape a real straight-alpha-over-transparent
        /// UI draw leaves behind) over an opaque black backdrop.
        ///
        /// Hand-derived expected value, matching `disabled_layer_1x.wgsl`'s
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
            let mut compositor =
                DisabledLayerCompositor::new(host.device(), host.format(), size, size, 1);
            let center = size / 2;
            compositor.ensure_layer_target(host.device());
            compositor.ensure_backdrop_snapshot(host.device(), (0, 0, size, size));

            clear_view(
                host.device(),
                host.queue(),
                compositor
                    .layer_view()
                    .expect("ensure_layer_target must have built layer_view (1x)"),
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
                (0, 0, size, size),
                0.5,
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
            let mut compositor =
                DisabledLayerCompositor::new(host.device(), host.format(), size, size, 1);
            let center = size / 2;
            compositor.ensure_layer_target(host.device());
            compositor.ensure_backdrop_snapshot(host.device(), (0, 0, size, size));

            // A half-alpha white layer so the backdrop actually shows
            // through — a fully opaque layer would make the backdrop
            // irrelevant to the result, defeating the point of this test.
            clear_view(
                host.device(),
                host.queue(),
                compositor
                    .layer_view()
                    .expect("ensure_layer_target must have built layer_view (1x)"),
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
                    (0, 0, size, size),
                    0.5,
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
                    (0, 0, size, size),
                    0.5,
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
            let mut compositor =
                DisabledLayerCompositor::new(host.device(), host.format(), size, size, 1);
            let center = size / 2;
            compositor.ensure_layer_target(host.device());
            compositor.ensure_backdrop_snapshot(host.device(), (0, 0, size, size));

            clear_view(
                host.device(),
                host.queue(),
                compositor
                    .layer_view()
                    .expect("ensure_layer_target must have built layer_view (1x)"),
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
                (0, 0, size, size),
                0.5,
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
            let mut compositor = DisabledLayerCompositor::new(host.device(), format, size, size, 1);
            compositor.ensure_layer_target(host.device());
            compositor.ensure_backdrop_snapshot(host.device(), (size / 2, 0, size / 2, size));

            clear_view(
                host.device(),
                host.queue(),
                compositor
                    .layer_view()
                    .expect("ensure_layer_target must have built layer_view (1x)"),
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
                (size / 2, 0, size / 2, size),
                0.5,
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
            resolve_and_read_pixels(device, queue, view, format, size, [(size / 2, size / 2)])[0]
        }

        fn resolve_and_read_pixels<const N: usize>(
            device: &wgpu::Device,
            queue: &wgpu::Queue,
            view: &wgpu::TextureView,
            format: wgpu::TextureFormat,
            size: u32,
            coordinates: [(u32, u32); N],
        ) -> [[u8; 4]; N] {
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
            crate::render::force_msaa_resolve(&mut encoder, view, &resolve_view);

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
            coordinates.map(|(x, y)| {
                let px = (y * padded_bpr + x * 4) as usize;
                [data[px], data[px + 1], data[px + 2], data[px + 3]]
            })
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
                // #533 review round 5: `TEXTURE_BINDING` on top of
                // `RENDER_ATTACHMENT` — the composite's own MSAA path now
                // binds `draw_target` (this texture's own view) as the
                // backdrop-copy pass's source, mirroring what production
                // needs from `super::create_msaa_color_view` for the same
                // reason.
                usage: wgpu::TextureUsages::RENDER_ATTACHMENT
                    | wgpu::TextureUsages::TEXTURE_BINDING,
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
        /// `disabled_layer_msaa.wgsl`'s `fs_composite_msaa` doc now describes —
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

            let mut compositor =
                DisabledLayerCompositor::new(host.device(), format, size, size, sample_count);
            compositor.ensure_layer_target(host.device());
            compositor.ensure_backdrop_snapshot(host.device(), (0, 0, size, size));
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
                    .expect("ensure_layer_target must build a layer_msaa_view"),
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
                (0, 0, size, size),
                0.5,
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
        /// mirrors in WGSL (see `disabled_layer_msaa.wgsl`'s own doc), rather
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

            let mut compositor =
                DisabledLayerCompositor::new(host.device(), format, size, size, sample_count);
            compositor.ensure_layer_target(host.device());
            compositor.ensure_backdrop_snapshot(host.device(), (0, 0, size, size));
            // The layer's fill genuinely, fully covers this pixel — no AA
            // edge here at all, just the material's own low alpha,
            // identical on every sample (straight color is white: r=g=b=a
            // premultiplied means straight_rgb = rgb/a = (1,1,1)).
            clear_view(
                host.device(),
                host.queue(),
                compositor
                    .layer_msaa_view()
                    .expect("ensure_layer_target must build a layer_msaa_view"),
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
                // #533 review round 5: `TEXTURE_BINDING` on top of
                // `RENDER_ATTACHMENT` — the composite's own MSAA path now
                // binds `draw_target` (this texture's own view) as the
                // backdrop-copy pass's source, mirroring what production
                // needs from `super::create_msaa_color_view` for the same
                // reason.
                usage: wgpu::TextureUsages::RENDER_ATTACHMENT
                    | wgpu::TextureUsages::TEXTURE_BINDING,
                view_formats: &[],
            });
            let draw_view = draw_texture.create_view(&wgpu::TextureViewDescriptor::default());
            // #533 review round 5: this is now *both* the pre-existing
            // content *and* the real backdrop the MSAA composite reads
            // (`draw_target` itself, per sample — there is no longer a
            // separate `source` to clear independently; `host.texture()`
            // below is unused on the MSAA path, see `DisabledLayerCompositor::composite`'s
            // own doc). Solid green, not black: round 3's bug (discarding
            // every sample) would leave this pixel exactly green
            // (0, 255, 0, 255) — clearly distinguishable from the hand-
            // derived expected value below only because the R/B channels
            // differ from a no-op; a black choice here couldn't tell the
            // two apart (both would read near-zero).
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
                (0, 0, size, size),
                0.5,
            );
            host.queue().submit(Some(encoder.finish()));

            let after = resolve_and_read(host.device(), host.queue(), &draw_view, format, size);

            // Same two-step formula `disabled_layer_1x.wgsl`/`disabled_layer_msaa.wgsl`'s
            // `composite_sample`
            // applies on the GPU: `enabled_lin = layer.rgb + backdrop*(1 -
            // layer.a)`. #533 review round 5: the backdrop here is the
            // *green* `draw_view` was pre-cleared to above (the real,
            // per-sample `draw_target`, not an independent `host.clear`
            // anymore) — R/B reduce to the same `layer.rgb = alpha` shape
            // (backdrop component 0) as
            // `composite_matches_the_hand_derived_group_opacity_formula`'s
            // own black-backdrop case; G's backdrop component is 1, so
            // `enabled_lin.g = alpha + 1*(1 - alpha) = 1` exactly, and the
            // 50% mix toward an already-1.0 backdrop stays 1.0.
            let mixed_srgb_rb = 0.5 * linear_to_srgb(alpha);
            let expected_component_rb = srgb_to_linear(mixed_srgb_rb);
            let expected_byte_rb = (expected_component_rb * 255.0).round() as i32;
            let tolerance = 8i32;
            for (channel, name, expected_byte) in [
                (after[0], "R", expected_byte_rb),
                (after[1], "G", 255),
                (after[2], "B", expected_byte_rb),
            ] {
                let diff = (channel as i32 - expected_byte).abs();
                assert!(
                    diff <= tolerance,
                    "{name} channel {channel} should land within {tolerance} of the \
                     hand-derived expected value {expected_byte} for a fully-covered, \
                     low-alpha ({alpha}) disabled fill over the green `draw_view` \
                     backdrop — got {after:?}. Round 3's bug discarded every sample \
                     here (rounding {alpha} * {sample_count} down to zero covered \
                     samples), leaving the pre-existing green (0, 255, 0, 255) \
                     untouched instead — R/B would then read 0, not ~{expected_byte_rb}."
                );
            }
        }

        /// Draw a fullscreen triangle whose fragment shader only writes
        /// samples `2` and `3` of a 4x MSAA attachment — `idx == 0 || idx
        /// == 1` discards, leaving those two samples at whatever the
        /// attachment already held (same `@builtin(sample_index)`
        /// per-invocation mechanism [`draw_sample_pattern`] and
        /// `disabled_layer_msaa.wgsl`'s own `fs_composite_msaa` both rely on).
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
            draw_msaa_samples(
                device,
                queue,
                format,
                view,
                sample_count,
                [None, None, Some(color), Some(color)],
                load,
            );
        }

        fn draw_msaa_samples(
            device: &wgpu::Device,
            queue: &wgpu::Queue,
            format: wgpu::TextureFormat,
            view: &wgpu::TextureView,
            sample_count: u32,
            colors: [Option<[f32; 4]>; 4],
            load: bool,
        ) {
            let cases: String = colors
                .into_iter()
                .enumerate()
                .filter_map(|(sample, color)| {
                    let [r, g, b, a] = color?;
                    Some(format!(
                        "case {sample}u: {{ return vec4<f32>({r}, {g}, {b}, {a}); }}\n"
                    ))
                })
                .collect();
            let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
                label: Some("disabled layer test MSAA sample colors"),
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
fn fs_sample_color(@builtin(sample_index) idx: u32) -> @location(0) vec4<f32> {{
    switch idx {{
        {cases}
        default: {{}}
    }}
    discard;
    return vec4<f32>(0.0);
}}
"#,
                    )
                    .into(),
                ),
            });
            let layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
                label: Some("disabled layer test MSAA sample colors"),
                bind_group_layouts: &[],
                immediate_size: 0,
            });
            let pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some("disabled layer test MSAA sample colors"),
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
                    entry_point: Some("fs_sample_color"),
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
                label: Some("disabled layer test MSAA sample colors"),
            });
            {
                let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                    label: Some("disabled layer test MSAA sample colors"),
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
        /// see `disabled_layer_msaa.wgsl`'s `fs_composite_msaa` doc for why —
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

            let mut compositor =
                DisabledLayerCompositor::new(host.device(), format, size, size, sample_count);
            compositor.ensure_layer_target(host.device());
            compositor.ensure_backdrop_snapshot(host.device(), (0, 0, size, size));
            // The layer's own geometry covers only samples 2 and 3 of every
            // pixel — built directly, not inferred from a resolved alpha.
            draw_touching_only_samples_two_and_three(
                host.device(),
                host.queue(),
                format,
                compositor
                    .layer_msaa_view()
                    .expect("ensure_layer_target must build a layer_msaa_view"),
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
                // #533 review round 5: `TEXTURE_BINDING` on top of
                // `RENDER_ATTACHMENT` — the composite's own MSAA path now
                // binds `draw_target` (this texture's own view) as the
                // backdrop-copy pass's source, mirroring what production
                // needs from `super::create_msaa_color_view` for the same
                // reason.
                usage: wgpu::TextureUsages::RENDER_ATTACHMENT
                    | wgpu::TextureUsages::TEXTURE_BINDING,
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
                (0, 0, size, size),
                0.5,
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

        /// #533 review round 8: the test above pins *which* samples a
        /// partial-coverage composite touches, but — as the review itself
        /// pointed out — it never checks the *color* it writes there,
        /// because its own "later draw" step overwrites exactly those
        /// samples before the final readback. This test checks the color
        /// directly: reads the resolved pixel immediately after
        /// compositing, with no later draw in between.
        ///
        /// The review's own worked example: an opaque black edge that
        /// truly covers 2 of 4 samples (built via
        /// [`draw_touching_only_samples_two_and_three`], exactly like the
        /// test above) over a plain, uniform white backdrop (so this test
        /// isolates the widget's own partial *coverage* from round 5's
        /// separate per-sample *backdrop* divergence, which
        /// `composite_preserves_the_backdrops_own_per_sample_divergence_under_msaa`
        /// already covers on its own). Hand-derived per `fs_composite_msaa`'s
        /// round 8 doc: `rb = avg(backdrop) = 1.0` (white, uniform); `re =
        /// avg(enabled) = 0.5` (2 covered samples at `enabled = 0` — opaque
        /// black fully replaces the backdrop — and 2 uncovered samples at
        /// `enabled = backdrop = 1.0`); `css_target =
        /// srgb_to_linear(mix(srgb(1.0), srgb(0.5), 0.5))` ≈ `0.725` →
        /// resolved byte ≈ 185. The pre-round-8 formula (mixing each
        /// covered sample individually, in sRGB space, *before* the
        /// hardware's own linear resolve) instead lands ≈ 155 — the
        /// review's own reported bug, reproduced here against the real
        /// shader rather than only reasoned about by hand.
        #[test]
        fn adjacent_disabled_layers_keep_correct_msaa_edge_color_until_resolve() {
            let size = 32u32;
            let sample_count = 4u32;
            let host = host(size, size);
            let format = host.format();

            // Uniform white backdrop, everywhere — isolates the widget's
            // own partial coverage from any backdrop divergence.
            host.clear(wgpu::Color {
                r: 1.0,
                g: 1.0,
                b: 1.0,
                a: 1.0,
            });

            let mut compositor =
                DisabledLayerCompositor::new(host.device(), format, size, size, sample_count);
            compositor.ensure_layer_target(host.device());
            let half = size / 2;
            compositor.ensure_backdrop_snapshot(host.device(), (0, 0, half, size));
            // The layer's own geometry genuinely covers only samples 2 and
            // 3 of every pixel — opaque black, same as the partial-coverage
            // test above.
            draw_touching_only_samples_two_and_three(
                host.device(),
                host.queue(),
                format,
                compositor
                    .layer_msaa_view()
                    .expect("ensure_layer_target must build a layer_msaa_view"),
                sample_count,
                [0.0, 0.0, 0.0, 1.0],
                false,
            );

            let draw_texture = host.device().create_texture(&wgpu::TextureDescriptor {
                label: Some("disabled_layer MSAA edge-color test draw attachment"),
                size: wgpu::Extent3d {
                    width: size,
                    height: size,
                    depth_or_array_layers: 1,
                },
                mip_level_count: 1,
                sample_count,
                dimension: wgpu::TextureDimension::D2,
                format,
                usage: wgpu::TextureUsages::RENDER_ATTACHMENT
                    | wgpu::TextureUsages::TEXTURE_BINDING,
                view_formats: &[],
            });
            let draw_view = draw_texture.create_view(&wgpu::TextureViewDescriptor::default());
            clear_view(
                host.device(),
                host.queue(),
                &draw_view,
                wgpu::Color {
                    r: 1.0,
                    g: 1.0,
                    b: 1.0,
                    a: 1.0,
                },
            );

            let mut encoder =
                host.device()
                    .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                        label: Some("disabled_layer MSAA edge-color test composite encoder"),
                    });
            // Composite adjacent layers into the same live target before
            // the readback consumer asks for a single resolve.
            for x in [0, half] {
                compositor.composite(
                    host.device(),
                    &mut encoder,
                    host.texture(),
                    &draw_view,
                    (x, 0, half, size),
                    0.5,
                );
            }
            host.queue().submit(Some(encoder.finish()));

            let pixels = resolve_and_read_pixels(
                host.device(),
                host.queue(),
                &draw_view,
                format,
                size,
                [(half / 2, half), (half + half / 2, half)],
            );
            for pixel in pixels {
                assert!(
                    pixel[..3].iter().all(|channel| channel.abs_diff(185) <= 6) && pixel[3] == 255,
                    "expected an opaque dimmed 2-of-4 MSAA edge near 185, got {pixel:?}"
                );
            }
        }

        /// #533 review round 5 (Finding 3): every scratch texture starts
        /// out unallocated, and only the pair matching `sample_count`
        /// (never both) exists after the matching `ensure_*` call — the
        /// whole point of making these lazy in the first place. Also pins
        /// the MSAA backdrop snapshot's own "grow, never shrink" sizing
        /// policy (see [`DisabledLayerCompositor::ensure_backdrop_snapshot`]'s
        /// own doc): sized to the scissor it's first asked for, grown when
        /// asked for a bigger one, left alone when asked for a smaller one.
        #[test]
        fn compositor_allocates_its_scratch_textures_lazily_and_exclusively_by_sample_count() {
            let size = 32u32;

            let host_1x = host(size, size);
            let mut compositor_1x =
                DisabledLayerCompositor::new(host_1x.device(), host_1x.format(), size, size, 1);
            assert!(
                compositor_1x.layer_view.is_none()
                    && compositor_1x.layer_msaa_view.is_none()
                    && compositor_1x.backdrop_snapshot.is_none()
                    && compositor_1x.backdrop_snapshot_msaa.is_none(),
                "every scratch texture must start unallocated, before any \
                 disabled widget is ever composited"
            );
            compositor_1x.ensure_layer_target(host_1x.device());
            compositor_1x.ensure_backdrop_snapshot(host_1x.device(), (0, 0, size, size));
            assert!(
                compositor_1x.layer_view.is_some(),
                "1x must build the resolved layer target on first use"
            );
            assert!(
                compositor_1x.layer_msaa_view.is_none(),
                "1x must never build the MSAA layer target"
            );
            assert!(
                compositor_1x.backdrop_snapshot.is_some(),
                "1x must build the resolved backdrop snapshot on first use"
            );
            assert!(
                compositor_1x.backdrop_snapshot_msaa.is_none(),
                "1x must never build the MSAA backdrop snapshot"
            );

            let host_msaa = host(size, size);
            let mut compositor_msaa =
                DisabledLayerCompositor::new(host_msaa.device(), host_msaa.format(), size, size, 4);
            assert!(
                compositor_msaa.layer_view.is_none()
                    && compositor_msaa.layer_msaa_view.is_none()
                    && compositor_msaa.backdrop_snapshot.is_none()
                    && compositor_msaa.backdrop_snapshot_msaa.is_none(),
                "every scratch texture must start unallocated under MSAA too"
            );
            compositor_msaa.ensure_layer_target(host_msaa.device());
            compositor_msaa
                .ensure_backdrop_snapshot(host_msaa.device(), (0, 0, size / 2, size / 2));
            assert!(
                compositor_msaa.layer_view.is_none(),
                "MSAA must never build the resolved layer target — nothing \
                 reads it, `fs_composite_msaa` reads layer_msaa_view directly"
            );
            assert!(
                compositor_msaa.layer_msaa_view.is_some(),
                "MSAA must build the MSAA layer target on first use"
            );
            assert!(
                compositor_msaa.backdrop_snapshot.is_none(),
                "MSAA must never build the resolved (1x) backdrop snapshot"
            );
            let snapshot = compositor_msaa
                .backdrop_snapshot_msaa
                .as_ref()
                .expect("MSAA must build its own backdrop snapshot on first use");
            assert_eq!(
                (snapshot.width, snapshot.height),
                (size / 2, size / 2),
                "sized to the scissor it was first asked for, not the full window"
            );

            // Grow: a bigger scissor widens the snapshot.
            compositor_msaa.ensure_backdrop_snapshot(host_msaa.device(), (0, 0, size, size));
            let grown = compositor_msaa
                .backdrop_snapshot_msaa
                .as_ref()
                .expect("still built after growing");
            assert_eq!(
                (grown.width, grown.height),
                (size, size),
                "a bigger scissor must grow the snapshot"
            );

            // Never shrink: a smaller scissor afterward reuses what's
            // already allocated rather than reallocating down and back up.
            compositor_msaa.ensure_backdrop_snapshot(host_msaa.device(), (0, 0, 4, 4));
            let still_grown = compositor_msaa
                .backdrop_snapshot_msaa
                .as_ref()
                .expect("still built after a smaller request");
            assert_eq!(
                (still_grown.width, still_grown.height),
                (size, size),
                "a smaller scissor afterward must not shrink the snapshot \
                 back down — it only ever grows"
            );
        }

        /// Draw a solid, uniform color across every sample of `view`,
        /// restricted to `scissor` — like [`draw_sample_pattern`] but with
        /// no per-sample divergence at all (every sample gets the same
        /// color), and scissored rather than always covering the whole
        /// attachment. `load` mirrors
        /// [`draw_touching_only_samples_two_and_three`]'s own parameter.
        #[allow(clippy::too_many_arguments)]
        fn draw_solid_color_msaa(
            device: &wgpu::Device,
            queue: &wgpu::Queue,
            format: wgpu::TextureFormat,
            view: &wgpu::TextureView,
            sample_count: u32,
            color: [f32; 4],
            scissor: (u32, u32, u32, u32),
            load: bool,
        ) {
            let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
                label: Some("disabled_layer MSAA test solid-color shader"),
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
fn fs_solid_color() -> @location(0) vec4<f32> {{
    return vec4<f32>({}, {}, {}, {});
}}
"#,
                        color[0], color[1], color[2], color[3]
                    )
                    .into(),
                ),
            });
            let layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
                label: Some("disabled_layer MSAA test solid-color layout"),
                bind_group_layouts: &[],
                immediate_size: 0,
            });
            let pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some("disabled_layer MSAA test solid-color pipeline"),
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
                    entry_point: Some("fs_solid_color"),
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
                label: Some("disabled_layer MSAA test solid-color encoder"),
            });
            {
                let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                    label: Some("disabled_layer MSAA test solid-color pass"),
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
                let (x, y, width, height) = scissor;
                pass.set_scissor_rect(x, y, width, height);
                pass.draw(0..3, 0..1);
            }
            queue.submit(Some(encoder.finish()));
        }

        /// #533 review round 5, Finding 2: the core regression that round's
        /// review caught — the MSAA composite used to read each layer
        /// sample individually but still blend it against the pixel's
        /// *resolved* (averaged) backdrop, losing genuine per-sample
        /// backdrop divergence a rotated image edge (or, here, a deliberate
        /// hand-built split) can produce via ordinary hardware
        /// rasterization, with no shader anywhere needing to read
        /// `@builtin(sample_index)` itself for that divergence to exist.
        ///
        /// [`draw_sample_pattern`] gives a 4x MSAA attachment with a known,
        /// *uniform* per-sample split (even samples solid red, odd solid
        /// blue) to stand in for that rotated-edge case — a deliberately
        /// *opaque* white layer (not a translucent one), covering every
        /// sample identically (no widget-edge coverage variation at all;
        /// `composite_preserves_msaa_samples_at_partial_layer_coverage`
        /// covers that separately), is used so the backdrop enters the
        /// composite formula only through the final 50% mix, never the
        /// first (`enabled_lin`) step, keeping the hand-derivation in one
        /// place.
        ///
        /// #533 review round 8 changed this test's own expected numbers —
        /// not by weakening what this test checks, but because round 8
        /// proved the number this test used to pin was itself wrong. Every
        /// sample here is covered identically (no AA edge from the
        /// widget's own geometry), so `fs_composite_msaa`'s own per-channel
        /// `k` (see its doc) is applied uniformly to every sample, and
        /// averaging a `mix` at one fixed `k` over several per-sample
        /// `(backdrop, enabled)` pairs is *algebraically identical* to
        /// resolving the backdrop first and mixing once — this is forced by
        /// linearity of averaging, not a choice this fix makes. What this
        /// test's old doc called "the bug" (resolve-then-composite) is
        /// exactly the single correct CSS group-opacity answer once every
        /// sample's own enabled appearance already agrees — CSS `opacity`
        /// has no sub-pixel concept, so there is exactly one real backdrop
        /// to blend 50% toward at this one logical pixel, and it must be
        /// the backdrop's own real average, not an arbitrary per-sample
        /// split that a flat material's own opacity happens to be blind to
        /// anyway. Round 5's real finding — a widget whose *own* coverage
        /// also varies sample-to-sample at the same pixel the backdrop
        /// diverges at — is still fixed and still covered: see the new
        /// `composite_resolves_the_correct_dimmed_color_at_a_partially_covered_msaa_edge`
        /// test below, whose backdrop is uniform but whose *layer* coverage
        /// is partial, and whose covered samples still each mix against
        /// their own real per-sample backdrop (`fs_composite_msaa`'s own
        /// `this_backdrop`, not the averaged `resolved_backdrop`) — not a
        /// case this test's own uniform-coverage setup can exercise at all.
        ///
        /// Hand-derived against `fs_composite_msaa`'s round 8 formula: `rb
        /// = avg(backdrop) = (0.5, 0, 0.5)` (2 red + 2 blue); `re =
        /// avg(enabled) = (1, 1, 1)` (opaque white, every sample, backdrop-
        /// independent). `css_target = srgb_to_linear(mix(srgb(rb),
        /// srgb(re), 0.5))` ≈ `(0.725, 0.214, 0.725)` on R/B (the G channel
        /// has no real divergence at all — both red `(1,0,0)` and blue
        /// `(0,0,1)` have `g = 0` — so it is identical to the pre-round-8
        /// value there). Resolved bytes ≈ `(185, 55, 185)`.
        #[test]
        fn composite_preserves_the_backdrops_own_per_sample_divergence_under_msaa() {
            let size = 32u32;
            let sample_count = 4u32;
            let host = host(size, size);
            let format = host.format();

            let (_draw_texture, draw_view) =
                draw_sample_pattern(host.device(), host.queue(), format, size, sample_count);

            let mut compositor =
                DisabledLayerCompositor::new(host.device(), format, size, size, sample_count);
            compositor.ensure_layer_target(host.device());
            compositor.ensure_backdrop_snapshot(host.device(), (0, 0, size, size));
            // Opaque white — `layer.a == 1.0` means the backdrop never
            // enters `enabled_lin` at all (`backdrop * (1 - 1) == 0`), only
            // the final 50% mix, keeping the hand-derivation above in one
            // step instead of two.
            clear_view(
                host.device(),
                host.queue(),
                compositor
                    .layer_msaa_view()
                    .expect("ensure_layer_target must build a layer_msaa_view"),
                wgpu::Color {
                    r: 1.0,
                    g: 1.0,
                    b: 1.0,
                    a: 1.0,
                },
            );

            let mut encoder =
                host.device()
                    .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                        label: Some("disabled_layer MSAA backdrop-divergence test encoder"),
                    });
            compositor.composite(
                host.device(),
                &mut encoder,
                host.texture(),
                &draw_view,
                (0, 0, size, size),
                0.5,
            );
            host.queue().submit(Some(encoder.finish()));

            let after = resolve_and_read(host.device(), host.queue(), &draw_view, format, size);

            let expected = [185i32, 55i32, 185i32];
            let tolerance = 12i32;
            for (channel, (got, name)) in [after[0], after[1], after[2]]
                .into_iter()
                .zip(["R", "G", "B"])
                .enumerate()
            {
                let diff = (got as i32 - expected[channel]).abs();
                assert!(
                    diff <= tolerance,
                    "{name} channel {got} should land within {tolerance} of the \
                     round-8 hand-derived value {} — got {after:?}. A composite \
                     that still mixed each sample individually *before* the \
                     resolve (the pre-round-8 formula) would instead land near \
                     155 on R/B, clearly outside this tolerance.",
                    expected[channel]
                );
            }
        }

        /// #533 review round 5: the MSAA counterpart of round 3's
        /// `composite_snapshots_only_the_scissor_rect_not_the_whole_backdrop`
        /// — that test caught the *1x* backdrop-copy reading from the wrong
        /// origin; this is the same failure mode for the *new* scissored,
        /// sample-indexed draw-copy `fs_copy_backdrop_sample` performs
        /// instead (`copy_texture_to_texture` can't address a multisampled
        /// texture by partial rect at all, see `DisabledLayerCompositor::composite`'s
        /// own doc, which is why this path exists).
        ///
        /// Builds a 4x MSAA live attachment with two distinct uniform
        /// halves — solid red left, solid blue right — then composites an
        /// *opaque* white layer scissored to the right half only, at a
        /// non-zero origin (`(16, 0, 16, 32)`): if the copy's own
        /// `copy_origin` were still hardcoded to `(0, 0)` regardless of the
        /// scissor, this pixel would read back the texture's *left*-half
        /// (red) content instead of the real blue backdrop actually behind
        /// it there.
        #[test]
        fn composite_reads_the_msaa_backdrop_snapshot_through_its_own_scissor_origin() {
            let size = 32u32;
            let sample_count = 4u32;
            let host = host(size, size);
            let format = host.format();

            let draw_texture = host.device().create_texture(&wgpu::TextureDescriptor {
                label: Some("disabled_layer MSAA origin test draw attachment"),
                size: wgpu::Extent3d {
                    width: size,
                    height: size,
                    depth_or_array_layers: 1,
                },
                mip_level_count: 1,
                sample_count,
                dimension: wgpu::TextureDimension::D2,
                format,
                usage: wgpu::TextureUsages::RENDER_ATTACHMENT
                    | wgpu::TextureUsages::TEXTURE_BINDING,
                view_formats: &[],
            });
            let draw_view = draw_texture.create_view(&wgpu::TextureViewDescriptor::default());

            // Left half red, right half blue — both uniform across every
            // sample (no per-sample divergence needed here; this test is
            // about the *origin*, not sample preservation, which the test
            // above already covers).
            draw_solid_color_msaa(
                host.device(),
                host.queue(),
                format,
                &draw_view,
                sample_count,
                [1.0, 0.0, 0.0, 1.0],
                (0, 0, size, size),
                false,
            );
            draw_solid_color_msaa(
                host.device(),
                host.queue(),
                format,
                &draw_view,
                sample_count,
                [0.0, 0.0, 1.0, 1.0],
                (size / 2, 0, size / 2, size),
                true,
            );

            let before = resolve_and_read(host.device(), host.queue(), &draw_view, format, size);
            assert_eq!(
                before,
                [0, 0, 255, 255],
                "sanity: the center of the right half must be plain blue before compositing"
            );

            let mut compositor =
                DisabledLayerCompositor::new(host.device(), format, size, size, sample_count);
            compositor.ensure_layer_target(host.device());
            let scissor = (size / 2, 0, size / 2, size);
            compositor.ensure_backdrop_snapshot(host.device(), scissor);
            // Opaque white, same reasoning as the test above: the backdrop
            // only enters the final 50% mix, keeping this test's own
            // hand-derivation one step.
            clear_view(
                host.device(),
                host.queue(),
                compositor
                    .layer_msaa_view()
                    .expect("ensure_layer_target must build a layer_msaa_view"),
                wgpu::Color {
                    r: 1.0,
                    g: 1.0,
                    b: 1.0,
                    a: 1.0,
                },
            );

            let mut encoder =
                host.device()
                    .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                        label: Some("disabled_layer MSAA origin test composite encoder"),
                    });
            compositor.composite(
                host.device(),
                &mut encoder,
                host.texture(),
                &draw_view,
                scissor,
                0.5,
            );
            host.queue().submit(Some(encoder.finish()));

            let after = resolve_and_read(host.device(), host.queue(), &draw_view, format, size);

            // Hand-derived exactly like `composite_preserves_the_backdrops_own_per_sample_divergence_under_msaa`'s
            // own uniform-sample case, against a *blue* backdrop:
            // `mix(linear_to_srgb((0,0,1)), linear_to_srgb((1,1,1)), 0.5)` =
            // `(0.5, 0.5, 1.0)` → `srgb_to_linear` → bytes ≈ `(55, 55, 255)`.
            // If `copy_origin` were still `(0, 0)`, this pixel would instead
            // read the red left half's content and land near `(255, 55, 55)`
            // — clearly outside this tolerance.
            let expected = [55i32, 55i32, 255i32];
            let tolerance = 15i32;
            for (channel, (got, name)) in after[..3].iter().zip(["R", "G", "B"]).enumerate() {
                let diff = (*got as i32 - expected[channel]).abs();
                assert!(
                    diff <= tolerance,
                    "{name} channel {got} should land within {tolerance} of the \
                     hand-derived expected value {} for a composite correctly \
                     reading the *blue* right-half backdrop through its own \
                     scissor origin — got {after:?}. A copy still sourced from \
                     origin (0, 0) regardless of `scissor` would instead read \
                     the red left half's content here.",
                    expected[channel]
                );
            }
        }

        /// #533 review round 9: the review's own exact complaint — "the
        /// disabled compositor copies only the button rectangle plus one
        /// physical pixel, cutting off the text" — proven directly against
        /// the real compositor, with a real walked disabled button's own
        /// real `Quad`/`Text` primitives (a custom theme with
        /// `button_height = 4.0`, the default font, so the label's own
        /// `line_height_px` reaches 8 physical pixels past the button's
        /// own shrunk layout rect on both the top and bottom edge — see
        /// `walker::tests::disabled_buttons_push_layer_marker_covers_a_label_overflowing_a_shrunk_button_rect`'s
        /// own doc for the exact formula).
        ///
        /// Runs the *same* real children (the walked `Quad` + `Text`,
        /// drawn into the layer view through the real
        /// `EmbeddedRenderer`/`BitmapTextSystem` tessellation + rasterize
        /// path, not a hand-built fullscreen shader) through the real
        /// `composite` twice, over a fresh plain-white backdrop each
        /// time, differing only in which scissor the layer's own bounds
        /// produce:
        ///
        /// - the *pre-fix* shape: `layer_scissor` fed the button's own
        ///   `Quad.rect` alone (what `push_layer` used to pass) — scans
        ///   the whole overflow band below the button (between the
        ///   button's own bottom edge and the label's own) and asserts
        ///   every pixel there is still the untouched plain white
        ///   backdrop: the glyph ink the embedded pass just drew into the
        ///   layer view at that location never reaches the final frame,
        ///   because `composite`'s own backdrop-snapshot copy and its own
        ///   scissored draw never touch anything outside the scissor.
        /// - the *real, current* shape: `layer_scissor` fed the actual
        ///   `PushLayer` marker's own real rect from this same walk — if
        ///   `render_button`'s own fix ever regresses back to passing
        ///   `rect` alone, this rect (and therefore this scissor) becomes
        ///   identical to the pre-fix one above, and this leg's own
        ///   "some real ink survived" assertion below fails along with
        ///   it. Asserts the same band now holds at least one pixel that
        ///   is *not* the plain white backdrop — the overflowing glyph
        ///   ink, dimmed through the real compositor's own #533 group
        ///   opacity, actually made it into the final frame.
        #[test]
        fn composite_preserves_a_disabled_buttons_overflowing_label_ink() {
            use crate::bridge::WgpuRendererRegistry;
            use crate::components::BlendSpace;
            use crate::render::embedded::{EmbeddedColorSpace, EmbeddedRenderer};
            use crate::render::layer_scissor;
            use crate::scene::{Primitive, Scene};
            use crate::theme::WgpuTheme;
            use crate::types::Size;
            use crate::walker::{walk_app_tree_cached_with_capabilities, WalkCache, WalkOptions};
            use mikui_core::components::{Button, Mikui as CoreMikui};
            use mikui_runtime::ButtonVariant;
            use mikui_text::BitmapTextSystem;
            use std::collections::HashMap;

            let width = 80u32;
            let height = 24u32;

            let mut theme = WgpuTheme::default();
            theme.tokens.spacing.button_height = 0.0;

            let disabled = CoreMikui::new().child(
                Button::new("Save")
                    .variant(ButtonVariant::Primary)
                    .on_press(|| {})
                    .disabled(true),
            );
            let registry = WgpuRendererRegistry::with_defaults();
            let text_system = BitmapTextSystem::new();
            let options = WalkOptions {
                viewport: Size::new(width as f32, height as f32),
                theme,
                text_system: &text_system,
                slug_font_id: None,
                slug_font_id_bold: None,
                slug_font_id_medium: None,
                caret_visible: true,
                focus_ring_fade_delta: 1.0,
                scroll_offsets: &HashMap::new(),
                hovered_node: None,
                armed_node: None,
                focused_node: None,
                root_backdrop: None,
                blend_space: BlendSpace::Linear,
            };
            let (out, _) = walk_app_tree_cached_with_capabilities(
                disabled.tree(),
                &registry,
                &options,
                &mut WalkCache::new(),
                true,
            )
            .expect("walk");
            let primitives = out.scene.primitives.clone();

            let push_at = primitives
                .iter()
                .position(|p| matches!(p, Primitive::PushLayer(_)))
                .expect("supports_disabled_layers must push a PushLayer marker");
            let crate::scene::Primitive::PushLayer(marker) = &primitives[push_at] else {
                unreachable!("position() already matched a PushLayer here");
            };
            let pop_at = primitives
                .iter()
                .position(|p| matches!(p, Primitive::PopLayer))
                .expect("every PushLayer must have a matching PopLayer");
            let button_rect = primitives[push_at + 1..pop_at]
                .iter()
                .find_map(|p| match p {
                    Primitive::Quad(q) => Some(q.rect),
                    _ => None,
                })
                .expect("the layer span must carry the button's own Quad");
            let label_rect = primitives[push_at + 1..pop_at]
                .iter()
                .find_map(|p| match p {
                    Primitive::Text(t) => Some(t.rect),
                    _ => None,
                })
                .expect("the layer span must carry the button's own label Text");
            let marker_rect = marker.rect;
            assert!(
                label_rect.height_end() > button_rect.height_end() + 2.0,
                "sanity: the label must really overflow below the button by \
                 more than the scissor's own 1px pad, or this test cannot \
                 tell the two scenarios apart — button={button_rect:?} \
                 label={label_rect:?}"
            );

            // Everything the layer's children actually paint — exactly the
            // real walked `Quad`/`Text`, nothing hand-built — drawn into a
            // scene the embedded pass can render through the real
            // tessellation + bitmap-glyph-rasterize path (#175/#234's own
            // pipeline, same one `capture_scene_rgba` already drives
            // against an `OffscreenRenderer` elsewhere in this crate).
            let mut children_scene = Scene::new(Size::new(width as f32, height as f32));
            children_scene.primitives = primitives[push_at + 1..pop_at].to_vec();

            let run_scenario = |layer_rect: crate::types::Rect| -> Vec<u8> {
                let host = host(width, height);
                host.clear(wgpu::Color {
                    r: 1.0,
                    g: 1.0,
                    b: 1.0,
                    a: 1.0,
                });

                let mut compositor =
                    DisabledLayerCompositor::new(host.device(), host.format(), width, height, 1);
                compositor.ensure_layer_target(host.device());
                let layer_view = compositor
                    .layer_view()
                    .expect("ensure_layer_target must build layer_view (1x)");
                clear_view(
                    host.device(),
                    host.queue(),
                    layer_view,
                    wgpu::Color::TRANSPARENT,
                );

                let mut embedded =
                    EmbeddedRenderer::new(host.device(), host.format(), EmbeddedColorSpace::Linear);
                let mut encoder =
                    host.device()
                        .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                            label: Some("disabled_layer overflow test children-draw encoder"),
                        });
                embedded.render_into(
                    host.device(),
                    host.queue(),
                    &mut encoder,
                    layer_view,
                    (width, height),
                    &children_scene,
                    &text_system,
                );
                host.queue().submit(Some(encoder.finish()));

                let scissor = layer_scissor(layer_rect, None, 1.0, 1.0, width, height)
                    .expect("the layer rect must intersect a target this size");
                compositor.ensure_backdrop_snapshot(host.device(), scissor);
                let mut encoder =
                    host.device()
                        .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                            label: Some("disabled_layer overflow test composite encoder"),
                        });
                compositor.composite(
                    host.device(),
                    &mut encoder,
                    host.texture(),
                    host.view(),
                    scissor,
                    0.5,
                );
                host.queue().submit(Some(encoder.finish()));
                host.read_rgba().expect("post-composite readback")
            };

            let white = [255u8, 255, 255, 255];

            // Ground truth, not a hand-derived guess about exactly which
            // rows a bitmap glyph's own real rasterized ink lands on: a
            // scissor covering the whole canvas composites back *every*
            // pixel the children draw touched, wherever it really is.
            // `overflow_pixels` is then just "real ink, outside the old
            // (pre-fix) scissor's own reach" — whatever that set actually
            // turns out to be for this font/text/size, not a prediction.
            let whole_canvas = crate::types::Rect::new(
                crate::types::Point::new(0.0, 0.0),
                Size::new(width as f32, height as f32),
            );
            let ground_truth = run_scenario(whole_canvas);
            let old_scissor = layer_scissor(button_rect, None, 1.0, 1.0, width, height)
                .expect("button_rect must intersect a target this size");
            let (old_x, old_y, old_w, old_h) = old_scissor;
            let outside_old_scissor = |x: u32, y: u32| -> bool {
                x < old_x || x >= old_x + old_w || y < old_y || y >= old_y + old_h
            };
            let overflow_pixels: Vec<(u32, u32)> = (0..height)
                .flat_map(|y| (0..width).map(move |x| (x, y)))
                .filter(|&(x, y)| {
                    outside_old_scissor(x, y) && pixel_at(&ground_truth, width, x, y) != white
                })
                .collect();
            assert!(
                !overflow_pixels.is_empty(),
                "sanity: this label (button_height=4.0 vs. the themed line \
                 height) must really paint at least one real ink pixel \
                 outside the button's own old scissor reach \
                 ({old_scissor:?}), or this test cannot reproduce the \
                 review's own reported bug at all — ground truth showed no \
                 such pixel"
            );

            let before_fix = run_scenario(button_rect);
            assert!(
                overflow_pixels
                    .iter()
                    .all(|&(x, y)| pixel_at(&before_fix, width, x, y) == white),
                "pre-fix shape: scissoring to the button's own rect alone \
                 must leave every real overflow-ink pixel exactly the \
                 untouched white backdrop — the label's own overflowing \
                 ink never reaches the composited frame. A non-white pixel \
                 here means this reproduction of the review's own reported \
                 bug is wrong, not that the bug is fixed."
            );

            let after_fix = run_scenario(marker_rect);
            assert!(
                overflow_pixels
                    .iter()
                    .any(|&(x, y)| pixel_at(&after_fix, width, x, y) != white),
                "the real, current PushLayer marker rect ({marker_rect:?}) \
                 must make the compositor preserve at least one real \
                 overflow-ink pixel that the pre-fix scissor above just \
                 lost — if `render_button` ever regresses back to passing \
                 the button's bare layout rect to `push_layer`, \
                 `marker_rect` collapses to `button_rect` and this \
                 assertion fails exactly like the pre-fix case above."
            );
        }

        // Read live samples before the hardware averages them. The scale makes
        // half-float values below the RGBA8 range visible in the readback.
        fn read_samples(
            host: &OffscreenRenderer,
            view: &wgpu::TextureView,
            samples: u32,
            scale: f32,
        ) -> Vec<[u8; 4]> {
            let device = host.device();
            let (texture_type, load) = if samples == 1 {
                ("texture_2d<f32>", "textureLoad(src, vec2<i32>(0), 0)")
            } else {
                (
                    "texture_multisampled_2d<f32>",
                    "textureLoad(src, vec2<i32>(0), i32(pos.x))",
                )
            };
            let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
                label: Some("disabled layer sample readback"),
                source: wgpu::ShaderSource::Wgsl(
                    format!(
                        r"
@group(0) @binding(0) var src: {texture_type};

@vertex
fn vs(@builtin(vertex_index) i: u32) -> @builtin(position) vec4<f32> {{
    let points = array(vec2(-1.0, -1.0), vec2(3.0, -1.0), vec2(-1.0, 3.0));
    return vec4(points[i], 0.0, 1.0);
}}

@fragment
fn fs(@builtin(position) pos: vec4<f32>) -> @location(0) vec4<f32> {{
    return {load} * {scale};
}}"
                    )
                    .into(),
                ),
            });
            let pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some("disabled layer sample readback"),
                layout: None,
                vertex: wgpu::VertexState {
                    module: &shader,
                    entry_point: Some("vs"),
                    buffers: &[],
                    compilation_options: Default::default(),
                },
                primitive: Default::default(),
                depth_stencil: None,
                multisample: Default::default(),
                fragment: Some(wgpu::FragmentState {
                    module: &shader,
                    entry_point: Some("fs"),
                    compilation_options: Default::default(),
                    targets: &[Some(host.format().into())],
                }),
                multiview_mask: None,
                cache: None,
            });
            let bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: None,
                layout: &pipeline.get_bind_group_layout(0),
                entries: &[wgpu::BindGroupEntry {
                    binding: 0,
                    resource: wgpu::BindingResource::TextureView(view),
                }],
            });
            let mut encoder = device.create_command_encoder(&Default::default());
            {
                let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                    color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                        view: host.view(),
                        depth_slice: None,
                        resolve_target: None,
                        ops: wgpu::Operations {
                            load: wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT),
                            store: wgpu::StoreOp::Store,
                        },
                    })],
                    ..Default::default()
                });
                pass.set_pipeline(&pipeline);
                pass.set_bind_group(0, &bind_group, &[]);
                pass.set_scissor_rect(0, 0, samples, 1);
                pass.draw(0..3, 0..1);
            }
            host.queue().submit(Some(encoder.finish()));
            let pixels = host.read_rgba().expect("sample readback");
            let (width, _) = host.size();
            (0..samples)
                .map(|x| pixel_at(&pixels, width, x, 0))
                .collect()
        }

        #[test]
        fn disabled_layer_is_continuous_across_opaque_backdrop_alpha() {
            use crate::types::linear_to_srgb;

            const SIZE: u32 = 8;
            let host = host(SIZE, SIZE);
            let device = host.device();
            let queue = host.queue();
            let scissor = (0, 0, SIZE, SIZE);
            let present = |[r, _, _, a]: [u8; 4]| {
                (linear_to_srgb(f32::from(r) / f32::from(a)) * f32::from(a)).round() as u8
            };
            for samples in [1, 4] {
                let msaa = crate::render::create_msaa_color_view(
                    device,
                    host.format(),
                    SIZE,
                    SIZE,
                    samples,
                );
                let view = msaa.as_ref().unwrap_or_else(|| host.view());
                let mut compositor =
                    DisabledLayerCompositor::new(device, host.format(), SIZE, SIZE, samples);
                compositor.ensure_layer_target(device);
                compositor.ensure_backdrop_snapshot(device, scissor);
                if samples == 1 {
                    clear_view(
                        device,
                        queue,
                        compositor.layer_view().unwrap(),
                        wgpu::Color {
                            a: 0.5,
                            ..wgpu::Color::TRANSPARENT
                        },
                    );
                } else {
                    draw_touching_only_samples_two_and_three(
                        device,
                        queue,
                        host.format(),
                        compositor.layer_msaa_view().unwrap(),
                        samples,
                        [0.0, 0.0, 0.0, 1.0],
                        false,
                    );
                }

                for (alpha_byte, mixed) in [(255, false), (254, false), (254, true)] {
                    if samples == 1 && mixed {
                        continue;
                    }
                    let alpha = f64::from(alpha_byte) / 255.0;
                    let gray = wgpu::Color {
                        r: alpha,
                        g: alpha,
                        b: alpha,
                        a: alpha,
                    };
                    clear_view(
                        device,
                        queue,
                        view,
                        if mixed { wgpu::Color::WHITE } else { gray },
                    );
                    if mixed {
                        let alpha = alpha as f32;
                        draw_touching_only_samples_two_and_three(
                            device,
                            queue,
                            host.format(),
                            view,
                            samples,
                            [alpha; 4],
                            true,
                        );
                    }
                    let mut encoder = device.create_command_encoder(&Default::default());
                    compositor.composite(device, &mut encoder, host.texture(), view, scissor, 0.5);
                    queue.submit(Some(encoder.finish()));
                    let pixel = if samples == 1 {
                        pixel_at(&host.read_rgba().unwrap(), SIZE, 0, 0)
                    } else {
                        resolve_and_read(device, queue, view, host.format(), SIZE)
                    };
                    assert!(
                        present(pixel).abs_diff(221) <= 2,
                        "{samples}x backdrop {alpha_byte}, mixed={mixed}: {pixel:?} presents as {}",
                        present(pixel),
                    );
                    assert!(pixel[3].abs_diff(alpha_byte) <= 1, "{pixel:?}");
                    if mixed {
                        let live = read_samples(&host, view, samples, 1.0);
                        assert_eq!(live[..2], [[255; 4]; 2]);
                        for sample in &live[2..] {
                            // An opaque black layer covers these two samples.
                            // The resolved linear target is about 184/255, so
                            // with two white samples each changed sample is ~113/255.
                            assert!(sample[3].abs_diff(255) <= 1, "{live:?}");
                            for channel in &sample[..3] {
                                assert!(channel.abs_diff(113) <= 2, "{live:?}");
                            }
                        }
                    }
                }
            }
        }

        #[test]
        fn disabled_layer_preserves_color_at_sub_epsilon_backdrop_alpha() {
            const SIZE: u32 = 8;
            const ALPHA: f64 = 1.0 / (1 << 22) as f64;
            let host = host(SIZE, SIZE);
            let device = host.device();
            let queue = host.queue();
            let scissor = (0, 0, SIZE, SIZE);
            for samples in [1, 4] {
                let format = wgpu::TextureFormat::Rgba16Float;
                let target = device.create_texture(&wgpu::TextureDescriptor {
                    label: Some("low-alpha disabled layer test target"),
                    size: wgpu::Extent3d {
                        width: SIZE,
                        height: SIZE,
                        depth_or_array_layers: 1,
                    },
                    mip_level_count: 1,
                    sample_count: samples,
                    dimension: wgpu::TextureDimension::D2,
                    format,
                    usage: wgpu::TextureUsages::RENDER_ATTACHMENT
                        | wgpu::TextureUsages::TEXTURE_BINDING
                        | if samples == 1 {
                            wgpu::TextureUsages::COPY_SRC
                        } else {
                            wgpu::TextureUsages::empty()
                        },
                    view_formats: &[],
                });
                let view = target.create_view(&Default::default());
                let mut compositor =
                    DisabledLayerCompositor::new(device, format, SIZE, SIZE, samples);
                compositor.ensure_layer_target(device);
                compositor.ensure_backdrop_snapshot(device, scissor);
                let layer = compositor
                    .layer_view()
                    .or_else(|| compositor.layer_msaa_view())
                    .unwrap();
                let green = wgpu::Color {
                    r: 0.0,
                    g: ALPHA,
                    b: 0.0,
                    a: ALPHA,
                };
                clear_view(device, queue, &view, green);
                clear_view(device, queue, layer, green);
                let mut encoder = device.create_command_encoder(&Default::default());
                compositor.composite(device, &mut encoder, &target, &view, scissor, 0.5);
                queue.submit(Some(encoder.finish()));
                // Same straight green at 1.5 * ALPHA, scaled to 0.75.
                // Allow one half-float subnormal step in the stored value.
                for pixel in read_samples(&host, &view, samples, (0.5 / ALPHA) as f32) {
                    assert!(pixel[3].abs_diff(191) <= 32, "{samples}x: {pixel:?}");
                    assert_eq!(pixel, [0, pixel[3], 0, pixel[3]], "{samples}x");
                }
            }
        }

        #[test]
        fn translucent_msaa_layer_keeps_uniform_straight_color_through_rounding() {
            const SIZE: u32 = 8;
            const SAMPLES: u32 = 4;
            let host = host(SIZE, SIZE);
            let device = host.device();
            let queue = host.queue();
            let view =
                crate::render::create_msaa_color_view(device, host.format(), SIZE, SIZE, SAMPLES)
                    .unwrap();
            let scissor = (0, 0, SIZE, SIZE);
            let mut compositor =
                DisabledLayerCompositor::new(device, host.format(), SIZE, SIZE, SAMPLES);
            compositor.ensure_layer_target(device);
            compositor.ensure_backdrop_snapshot(device, scissor);

            for (straight, backdrop, layer, opacity, expected_alpha, expected_pixel) in [
                (
                    [1.0, 1.0, 1.0],
                    [9, 9, 9, 8],
                    [22; 4],
                    0.5,
                    [20, 20, 20, 19],
                    [20; 4],
                ),
                (
                    [0.0, 1.0, 1.0],
                    [8, 9, 8, 9],
                    [22, 0, 22, 0],
                    0.5,
                    [19, 9, 19, 9],
                    [0, 14, 14, 14],
                ),
                (
                    [1.0, 0.5, 0.0],
                    [2, 2, 4, 4],
                    [22; 4],
                    0.5,
                    [13, 13, 15, 15],
                    [14, 7, 0, 14],
                ),
                ([1.0, 0.0, 1.0], [0; 4], [3; 4], 0.25, [1; 4], [1, 0, 1, 1]),
            ] {
                let colors = |alphas: [u8; 4]| {
                    alphas.map(|alpha| {
                        let a = f32::from(alpha) / 255.0;
                        let [r, g, b] = straight.map(|channel| channel * a);
                        (alpha > 0).then_some([r, g, b, a])
                    })
                };
                draw_msaa_samples(
                    device,
                    queue,
                    host.format(),
                    &view,
                    SAMPLES,
                    colors(backdrop),
                    false,
                );
                draw_msaa_samples(
                    device,
                    queue,
                    host.format(),
                    compositor.layer_msaa_view().unwrap(),
                    SAMPLES,
                    colors(layer),
                    false,
                );
                let before = read_samples(&host, &view, SAMPLES, 1.0);
                for (sample, alpha) in before.iter().zip(backdrop) {
                    assert_eq!(sample[3], alpha);
                }

                let mut encoder = device.create_command_encoder(&Default::default());
                compositor.composite(
                    device,
                    &mut encoder,
                    host.texture(),
                    &view,
                    scissor,
                    opacity,
                );
                queue.submit(Some(encoder.finish()));

                let after = read_samples(&host, &view, SAMPLES, 1.0);
                for (i, &[r, g, b, a]) in after.iter().enumerate() {
                    assert_eq!(a, expected_alpha[i], "{after:?}");
                    if layer[i] == 0 {
                        assert_eq!(after[i], before[i]);
                    }
                    for (byte, channel) in [r, g, b].into_iter().zip(straight) {
                        assert!(byte <= a, "{after:?}");
                        assert!(
                            (f32::from(byte) - channel * f32::from(a)).abs() <= 0.5,
                            "{after:?}"
                        );
                    }
                }
                // The fractional tint's half-byte ties must cancel across
                // samples. Check the sum before hardware resolve can round it.
                let alpha_sum: u32 = expected_alpha.into_iter().map(u32::from).sum();
                for (i, channel) in straight.into_iter().enumerate() {
                    let sum: u32 = after.iter().map(|sample| u32::from(sample[i])).sum();
                    assert_eq!(sum as f32, channel * alpha_sum as f32, "{after:?}");
                }
                assert_eq!(
                    resolve_and_read(device, queue, &view, host.format(), SIZE),
                    expected_pixel,
                );
            }
        }

        #[test]
        fn translucent_msaa_layer_resolves_group_opacity_with_mixed_backdrop_alpha() {
            const SIZE: u32 = 8;
            const SAMPLES: u32 = 4;
            let host = host(SIZE, SIZE);
            let device = host.device();
            let queue = host.queue();
            let view =
                crate::render::create_msaa_color_view(device, host.format(), SIZE, SIZE, SAMPLES)
                    .expect("multisampled draw target");
            let scissor = (0, 0, SIZE, SIZE);
            let mut compositor =
                DisabledLayerCompositor::new(device, host.format(), SIZE, SIZE, SAMPLES);
            compositor.ensure_layer_target(device);
            compositor.ensure_backdrop_snapshot(device, scissor);

            clear_view(device, queue, &view, wgpu::Color::BLACK);
            draw_touching_only_samples_two_and_three(
                device,
                queue,
                host.format(),
                &view,
                SAMPLES,
                [0.0, 0.0, 0.0, 16.0 / 255.0],
                true,
            );
            draw_touching_only_samples_two_and_three(
                device,
                queue,
                host.format(),
                compositor.layer_msaa_view().unwrap(),
                SAMPLES,
                [1.0; 4],
                false,
            );
            let before = read_samples(&host, &view, SAMPLES, 1.0);
            assert_eq!(
                before,
                [[0, 0, 0, 255], [0, 0, 0, 255], [0, 0, 0, 16], [0, 0, 0, 16]]
            );

            let mut encoder = device.create_command_encoder(&Default::default());
            compositor.composite(device, &mut encoder, host.texture(), &view, scissor, 0.5);
            queue.submit(Some(encoder.finish()));

            let after = read_samples(&host, &view, SAMPLES, 1.0);
            assert_eq!(after[..2], before[..2]);

            // The resolved backdrop is black at alpha 271/510. The enabled
            // appearance is linear half-gray at alpha 1. At half opacity,
            // mix those endpoints in premultiplied sRGB at alpha 781/1020
            // to get the straight color, then decode and premultiply by
            // the stored alpha, 780/1020.
            // The covered 135.5-byte alpha rounds down to 135 before
            // resolve. The untouched pair still contributes 255 each.
            assert_eq!(after[2][3], 135);
            assert_eq!(after[3][3], 135);
            assert_eq!(
                resolve_and_read(device, queue, &view, host.format(), SIZE),
                [38, 38, 38, 195],
            );
        }

        #[test]
        fn translucent_msaa_layer_keeps_the_source_over_alpha_after_resolve() {
            const SIZE: u32 = 8;
            let host = host(SIZE, SIZE);
            let device = host.device();
            let queue = host.queue();
            let draw_view =
                crate::render::create_msaa_color_view(device, host.format(), SIZE, SIZE, 4)
                    .expect("multisampled draw target");
            let mut compositor = DisabledLayerCompositor::new(device, host.format(), SIZE, SIZE, 4);
            let scissor = (0, 0, SIZE, SIZE);
            compositor.ensure_layer_target(device);
            compositor.ensure_backdrop_snapshot(device, scissor);
            clear_view(
                device,
                queue,
                &draw_view,
                wgpu::Color {
                    a: 0.25,
                    ..wgpu::Color::TRANSPARENT
                },
            );
            clear_view(
                device,
                queue,
                compositor.layer_msaa_view().unwrap(),
                wgpu::Color {
                    r: 0.5,
                    g: 0.5,
                    b: 0.5,
                    a: 0.5,
                },
            );

            let mut encoder = device.create_command_encoder(&Default::default());
            compositor.composite(
                device,
                &mut encoder,
                host.texture(),
                &draw_view,
                scissor,
                0.45,
            );
            queue.submit(Some(encoder.finish()));
            let [r, g, b, a] = resolve_and_read(device, queue, &draw_view, host.format(), SIZE);

            // Disabled source alpha is 0.5 * 0.45, over a destination at 0.25.
            assert!(a.abs_diff(107) <= 2, "unexpected resolved alpha {a}");
            assert!(
                r > 0 && r < a && r == g && g == b,
                "unexpected premultiplied pixel {:?}",
                [r, g, b, a]
            );
        }

        #[test]
        fn composite_preserves_the_childrens_own_fractional_clip_coverage_exactly_once() {
            use crate::components::DISABLED_CSS_ALPHA_FACTOR;
            use crate::render::embedded::{EmbeddedColorSpace, EmbeddedRenderer};
            use crate::scene::{Primitive, Quad, Scene};
            use crate::types::{Color, CornerRadii, Point, Rect, Size};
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
            compositor.ensure_layer_target(host.device());
            compositor.ensure_backdrop_snapshot(host.device(), (0, 0, SIZE, SIZE));
            let layer_view = compositor.layer_view().expect("single-sample layer");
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

            const BACKDROP_ALPHA: u8 = 64;
            clear_view(
                host.device(),
                host.queue(),
                host.view(),
                wgpu::Color {
                    a: f64::from(BACKDROP_ALPHA) / 255.0,
                    ..wgpu::Color::TRANSPARENT
                },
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
                (0, 0, SIZE, SIZE),
                DISABLED_CSS_ALPHA_FACTOR,
            );
            host.queue().submit(Some(composite_encoder.finish()));

            let disabled_rgba = host.read_rgba().expect("readback must succeed");
            let disabled_boundary = pixel_at(&disabled_rgba, SIZE, 1, 1)[3] as f32;
            assert_eq!(pixel_at(&disabled_rgba, SIZE, 0, 0)[3], BACKDROP_ALPHA);

            let uncovered = f32::from(255 - BACKDROP_ALPHA);
            let coverage = f32::from(enabled_boundary) / 255.0;
            let composite_alpha = |coverage| {
                f32::from(BACKDROP_ALPHA) + uncovered * coverage * DISABLED_CSS_ALPHA_FACTOR
            };
            let expected = composite_alpha(coverage);
            let double_applied = composite_alpha(coverage.powi(2));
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
                "expected boundary alpha {expected:.1}, got {disabled_boundary}; \
                 {BACKDROP_ALPHA} would indicate the edge was discarded and \
                 {double_applied:.1} would indicate that coverage was applied twice"
            );
        }
    }
}
