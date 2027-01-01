//! Host-owned GPU and frame — the borrowed-resources entry point (#175).
//!
//! `Renderer` is the winit-owned "standalone" shell (ADR
//! 0006/0007): it creates its own `wgpu::Instance`, requests its own adapter
//! / device / queue, negotiates its own `Surface` from an `Arc<Window>`, and
//! owns the per-frame command encoder and submission end-to-end.
//!
//! [`EmbeddedRenderer`] is the opposite: a third-party `wgpu`-based host
//! (a game or interactive engine) already owns an instance, adapter, device,
//! queue, and a frame target — its swapchain view, drawn into by its own 3D
//! scene. `EmbeddedRenderer` creates **none** of those. It borrows the host's
//! `Device` at construction (exactly the `mikui-wgpu` precedent — ADR
//! 0007 — of a GPU-resource crate taking a borrowed device/queue/format
//! rather than owning or re-deriving them) and, per frame, records its UI
//! render passes into the host's own [`wgpu::CommandEncoder`] and
//! [`wgpu::TextureView`] — after the host's 3D scene, before the host
//! presents. There is one command buffer and one `queue.submit` per frame:
//! the host's. `EmbeddedRenderer` never calls `submit`, never acquires a
//! surface texture, and never presents.
//!
//! ## What it does not (yet) support
//!
//! Phase 1 (#175) covered the triangle lane only; #234 extends
//! [`EmbeddedRenderer::render_into`](crate::EmbeddedRenderer::render_into)
//! to also drive the Slug vector-glyph lane (`slug` feature, ADR 0007) and
//! `Primitive::VectorPath`, the same ordered command-classification +
//! lane-flush shape [`crate::render::SurfaceRenderer::render`] already implements (see
//! [`crate::scene::command`]). #259 completes the component-text half of
//! that: under `slug`, `EmbeddedRenderer::set_slug_font` selects a
//! registered Slug face for every component `Primitive::Text` to route
//! through, mirroring `Renderer::set_slug_font` — `render_into` expands
//! the scene through `slug_text::expand_slug_text` before classification,
//! same as the standalone path. (These three names are plain code spans,
//! not doc links: all three exist only under `slug`, so a link would dangle
//! on an off-feature build.) Backdrop blur is opt-in through
//! [`render_into_with_backdrop`](crate::EmbeddedRenderer::render_into_with_backdrop), using a separate host
//! snapshot. The older `render_into` and `render_into_timed` calls still
//! skip backdrop interiors and preserve their shadows. Blur glass has no
//! separate tint quad; choose `GlassMode::Solid` as an explicit fallback.
//!
//! ## Color space
//!
//! The standalone `Renderer` always composites into a linear intermediate
//! target and defers the sRGB encode to a separate present pass (ADR 0006
//! §"Color space + blending"), because the final surface format is picked by
//! `Renderer::new` itself. `EmbeddedRenderer` has no such freedom — the
//! host's target format is whatever the host already uses for its own frame
//! — so it blends UI directly into that target. An encoded-UNORM disabled
//! layer first paints its own contents into transparent scratch, then
//! blends those contents once over the host target. Native linear RGBA8/sRGB
//! hosts can explicitly opt into `render_into_with_layers` with a copyable
//! texture; it snapshots the live backdrop for the native CSS group policy.
//! Legacy view entry points ignore linear layer markers. Use
//! [`try_render_into`](crate::EmbeddedRenderer::try_render_into) to receive a typed refusal instead.
//!
//! `target_format.is_srgb()` alone cannot decide how to draw into it: it only
//! tells us whether the GPU applies a hardware sRGB encode on write. Formats
//! where that's `false` split into two groups that need *opposite* handling —
//! a plain 8-bit UNORM format (`Bgra8Unorm`) stores perceptually-encoded sRGB
//! bytes with no hardware transform and needs a manual encode, while a linear
//! float format (`Rgba16Float`, an HDR intermediate) stores already-linear
//! values and needs **no** encode at all — encoding it would be the same bug
//! class as not encoding a UNORM target. Inferring the right answer from the
//! format alone silently mishandles whichever group the heuristic didn't
//! anticipate (filed and fixed as part of #175's review — see the module
//! tests), so [`EmbeddedRenderer::new`](crate::EmbeddedRenderer::new) takes an explicit
//! [`EmbeddedColorSpace`] instead of guessing:
//!
//! - [`EmbeddedColorSpace::Linear`] — the target either auto-encodes sRGB on
//!   write (`target_format.is_srgb()`) or is itself a linear store that
//!   expects already-linear values (e.g. `Rgba16Float`). Either way,
//!   `render_into` writes the same linear vertex colors
//!   `super::gui_vertices` already produces, untouched, through
//!   `ui_triangles.wgsl`'s `fs_ui_triangles` entry point. Alpha blending
//!   stays physically correct, in linear light — identical in spirit to the
//!   standalone path.
//! - [`EmbeddedColorSpace::EncodedUnorm`] — the target is a plain non-sRGB
//!   UNORM format that stores perceptually-encoded sRGB bytes directly, with
//!   no hardware transform on write (e.g. `Bgra8Unorm`). `render_into` draws
//!   through `fs_ui_triangles_encode_srgb` instead, which applies the linear
//!   -> sRGB OETF before the fixed-function blend stage. Blending then
//!   happens in gamma space rather than linear light — a documented Phase 1
//!   simplification for that one target-kind, accepted because inserting a
//!   linear intermediate + present blit here would itself be the "extra
//!   texture copy" the embedding contract rules out.
//!
//! The host, which alone knows what its target format actually means, picks
//! between the two — `EmbeddedRenderer` never inspects `target_format` to
//! decide.

use std::ops::Range;

#[cfg(feature = "slug")]
use mikui_text::FontId;
#[cfg(feature = "slug")]
use mikui_text::HintingMode;
use mikui_text::{FontRegistryRevision, TextSystem};

use crate::scene::command::{build_render_commands, classify_primitive, RenderCommand, RenderLane};
use crate::scene::ActiveTransform;
use crate::scene::Backend;
use crate::tessellation::{snap_stroked_quads, tessellate_primitives_with_scale};
use crate::Scene;

#[cfg(feature = "slug")]
use mikui_vector::{SlugBlobCache, SlugConfig};
#[cfg(feature = "slug")]
use mikui_wgpu::{SlugAdapter, SlugDrawList, SlugRun};

use super::image::{build_image_pipeline_clip_masked, image_vertex_buffer, ImageTextures};
use super::scrim::{ScrimDraw, ScrimRenderer};
use super::shadow::{
    build_shadow_pipeline_clip_masked, shadow_vertex_buffer, shadow_vertices_for_range,
};
use super::{
    apply_clip_mask_primitive, apply_clip_primitive, build_clip_mask_bind_group_layout,
    build_clip_mask_bind_group_with_size, build_ui_pipeline_clip_masked, empty_clip_mask,
    gui_vertices, layer_scissor, resolved_scissor, transform_layer_rect, validate_layer_primitives,
    ClipBox, ClipMask,
};
#[cfg(feature = "slug")]
use super::{scene_slug_glyphs, scene_vector_paths, vector_path_paints};

use super::buffer_init::BufferInit as _;

#[path = "embedded_backdrop.rs"]
mod embedded_backdrop;
pub use embedded_backdrop::{
    EmbeddedBackdropError, EmbeddedBackdropPolicy, EmbeddedBackdropTarget,
};

#[path = "embedded_bitmap_key.rs"]
mod bitmap_key;
use bitmap_key::BitmapKeyEq;

#[path = "embedded_layers.rs"]
mod embedded_layers;
pub use embedded_layers::EmbeddedLayerError;

/// Test-only timestamps on every actual pass; min(begin)..max(end) also
/// covers independent passes that a backend can overlap or reorder.
#[cfg(all(test, feature = "gpu-tests"))]
#[derive(Debug)]
pub(super) struct StudyPassTiming {
    pub(super) queries: wgpu::QuerySet,
    pub(super) count: std::sync::atomic::AtomicU32,
}

#[cfg(all(test, feature = "gpu-tests"))]
impl StudyPassTiming {
    pub(super) fn writes(&self) -> wgpu::RenderPassTimestampWrites<'_> {
        let index = self
            .count
            .fetch_add(2, std::sync::atomic::Ordering::Relaxed);
        assert!(index + 2 <= self.queries.count());
        wgpu::RenderPassTimestampWrites {
            query_set: &self.queries,
            beginning_of_pass_write_index: Some(index),
            end_of_pass_write_index: Some(index + 1),
        }
    }
}

/// How [`EmbeddedRenderer`] should treat the host's target format for color
/// output. See the module docs' "Color space" section for why this must be
/// declared explicitly rather than inferred from `wgpu::TextureFormat`.
///
/// The type is `mikui_color::SurfaceColorSpace`. Here `Linear` draws through
/// `fs_ui_triangles` and `EncodedUnorm` through
/// `fs_ui_triangles_encode_srgb`; the entry-point mapping lives in
/// `ColorSpaceEntryPoints` below.
pub use mikui_color::SurfaceColorSpace as EmbeddedColorSpace;

/// The shader entry points each [`EmbeddedColorSpace`] selects. A trait
/// because the type is foreign (`mikui-color`) and so cannot carry inherent
/// methods here.
trait ColorSpaceEntryPoints: Copy {
    #[cfg(test)]
    fn fragment_entry_point(self) -> &'static str;
    fn clip_masked_fragment_entry_point(self) -> &'static str;
    #[cfg(feature = "slug")]
    fn slug_fragment_entry_point(self) -> &'static str;
    #[cfg(feature = "slug")]
    fn slug_clip_masked_fragment_entry_point(self) -> &'static str;
    fn shadow_clip_masked_fragment_entry_point(self) -> &'static str;
    fn image_clip_masked_fragment_entry_point(self) -> &'static str;
}

impl ColorSpaceEntryPoints for EmbeddedColorSpace {
    /// Picks the UI fragment entry point for this color space. See the
    /// module docs' "Color space" section.
    ///
    /// Real dispatch now always builds through
    /// [`Self::clip_masked_fragment_entry_point`] instead (#511) — this
    /// plain mapping is kept `#[cfg(test)]`-only as a direct unit check
    /// on the `Linear`/`EncodedUnorm` -> entry-point pairing the masked
    /// one's own doc still points back to.
    #[cfg(test)]
    fn fragment_entry_point(self) -> &'static str {
        match self {
            EmbeddedColorSpace::Linear => "fs_ui_triangles",
            EmbeddedColorSpace::EncodedUnorm => "fs_ui_triangles_encode_srgb",
        }
    }

    /// #511: the [`Self::fragment_entry_point`] counterpart that also
    /// reads the `ScrollArea` clip-mask uniform — see
    /// `ui_triangles.wgsl`'s own `fs_ui_triangles_clip_masked` /
    /// `fs_ui_triangles_clip_masked_encode_srgb`.
    fn clip_masked_fragment_entry_point(self) -> &'static str {
        match self {
            EmbeddedColorSpace::Linear => "fs_ui_triangles_clip_masked",
            EmbeddedColorSpace::EncodedUnorm => "fs_ui_triangles_clip_masked_encode_srgb",
        }
    }

    /// Picks the Slug-lane fragment entry point for this color space (#234),
    /// mirroring [`Self::fragment_entry_point`] for the triangle lane — see
    /// the module docs' "Color space" section. `slug.wgsl`'s `fs_slug` makes
    /// the same pass-through assumption `fs_ui_triangles` does (the authored
    /// color is already linear and the target either auto-encodes on write
    /// or is itself a linear store); `fs_slug_encode_srgb` applies the same
    /// manual OETF `fs_ui_triangles_encode_srgb` does, for the one UNORM-
    /// target case that needs it. The linear entry point is `fs_slug_text`,
    /// which also reshapes text coverage for the linear-light blend
    /// (`mikui_color::text_coverage_for_linear_blend`); the encoded one blends
    /// on sRGB channels already, so it draws raw coverage.
    #[cfg(feature = "slug")]
    fn slug_fragment_entry_point(self) -> &'static str {
        match self {
            EmbeddedColorSpace::Linear => "fs_slug_text",
            EmbeddedColorSpace::EncodedUnorm => "fs_slug_encode_srgb",
        }
    }

    /// #511: the [`Self::slug_fragment_entry_point`] counterpart that also
    /// reads the `ScrollArea` clip-mask uniform — see `slug.wgsl`'s own
    /// `fs_slug_text_clip_masked` / `fs_slug_encode_srgb_clip_masked`.
    #[cfg(feature = "slug")]
    fn slug_clip_masked_fragment_entry_point(self) -> &'static str {
        match self {
            EmbeddedColorSpace::Linear => "fs_slug_text_clip_masked",
            EmbeddedColorSpace::EncodedUnorm => "fs_slug_encode_srgb_clip_masked",
        }
    }

    /// #511: reads the `ScrollArea` clip-mask uniform — see
    /// `shadow.wgsl`'s own `fs_shadow_clip_masked` /
    /// `fs_shadow_encode_srgb_clip_masked`.
    fn shadow_clip_masked_fragment_entry_point(self) -> &'static str {
        match self {
            EmbeddedColorSpace::Linear => "fs_shadow_clip_masked",
            EmbeddedColorSpace::EncodedUnorm => "fs_shadow_encode_srgb_clip_masked",
        }
    }

    /// #321: the Image-lane fragment entry point for this color space,
    /// mirroring [`Self::shadow_clip_masked_fragment_entry_point`] — see
    /// `image.wgsl`'s own `fs_image_clip_masked` / `fs_image_clip_masked_
    /// encode_srgb`. `image.wgsl`'s `fs_image_clip_masked` makes the same
    /// pass-through assumption `fs_ui_triangles_clip_masked` does (the
    /// sampled texel is already linear — `image_texture` is always an
    /// `*Srgb` view, see `render::image::upload_rgba8_srgb`/
    /// `register_host_texture` — and the target either auto-encodes on
    /// write or is itself a linear store); `fs_image_clip_masked_encode_srgb`
    /// applies the same manual OETF for the one UNORM-target case that
    /// needs it.
    fn image_clip_masked_fragment_entry_point(self) -> &'static str {
        match self {
            EmbeddedColorSpace::Linear => "fs_image_clip_masked",
            EmbeddedColorSpace::EncodedUnorm => "fs_image_clip_masked_encode_srgb",
        }
    }
}

/// Logical GPU bytes for one embedded render call. Frame counters start
/// at zero and reset even when no pass is encoded. Cache capacities can
/// survive empty frames. Slug fields are zero without the Slug feature.
///
/// Excludes host textures, targets, layer and blur intermediates, pipeline
/// resources, allocator padding and other in-flight frames. This is not a
/// measurement of device residency.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct EmbeddedFrameMemory {
    /// Fresh triangle vertex buffers.
    pub triangle_vertex_bytes: u64,
    /// Previously allocated triangle buffers drawn again this frame.
    pub triangle_reused_bytes: u64,
    /// Retained triangle capacity after preparation. Already included in
    /// either fresh or reused bytes, never added to the frame total again.
    pub triangle_cache_bytes: u64,
    /// Fresh analytic shadow vertex buffers.
    pub shadow_vertex_bytes: u64,
    /// Fresh textured quad vertex buffers, including draws of host images.
    pub image_vertex_bytes: u64,
    /// Newly decoded RGBA8 textures, also included in the references below.
    pub image_texture_allocated_bytes: u64,
    /// Distinct decoded textures referenced by prepared draws, including
    /// any evicted from the cache later in this call.
    pub image_texture_referenced_bytes: u64,
    /// All decoded textures still cached after preparation, including idle ones.
    pub image_cache_bytes: u64,
    /// Fresh storage buffers for nonempty rounded masks.
    pub clip_mask_bytes: u64,
    /// Single empty-mask storage buffer retained from construction.
    pub noop_clip_mask_bytes: u64,
    /// Whether any draw referenced that shared buffer this frame.
    pub used_noop_clip_mask: bool,
    /// Fresh Slug draw buffers, including uncached fallback geometry.
    pub slug_draw_bytes: u64,
    /// Curve, band and index payload written this frame.
    pub slug_geometry_uploaded_bytes: u64,
    /// Distinct Slug arena capacities referenced by this frame.
    pub slug_geometry_resident_bytes: u64,
}

impl EmbeddedFrameMemory {
    /// Fresh draw and mask buffers only. Excludes texture and arena capacity.
    pub fn transient_buffer_bytes(&self) -> u64 {
        self.triangle_vertex_bytes
            + self.shadow_vertex_bytes
            + self.image_vertex_bytes
            + self.clip_mask_bytes
            + self.slug_draw_bytes
    }

    /// Transient allocations plus shared resources referenced once per
    /// allocation. Cache totals and upload traffic overlap these bytes.
    pub fn ui_gpu_mem_bytes(&self) -> u64 {
        self.transient_buffer_bytes()
            + self.triangle_reused_bytes
            + self.image_texture_referenced_bytes
            + self.slug_geometry_resident_bytes
            + if self.used_noop_clip_mask {
                self.noop_clip_mask_bytes
            } else {
                0
            }
    }
}

// One exact, ordered snapshot per renderer. Cap both the GPU payload and the
// CPU key/run list. Never retain arbitrary image, layout or vector allocations.
const MAX_TRIANGLE_BUFFER_BYTES: u64 = 4 * 1024 * 1024;
const MAX_TRIANGLE_PRIMITIVES: usize = 512;
const MAX_BITMAP_TEXT_BYTES: usize = 16 * 1024;

#[derive(Debug)]
struct TriangleGeometry {
    viewport: crate::Size,
    target_size: (u32, u32),
    /// Decides where a scrim ends a triangle run.
    readable: bool,
    revision: FontRegistryRevision,
    primitives: Box<[Option<crate::Primitive>]>,
    // One slot per triangle flush, even when a run emitted no vertices.
    runs: Vec<Option<(wgpu::Buffer, u32)>>,
}

impl TriangleGeometry {
    fn eligible(primitives: &[crate::Primitive]) -> bool {
        use crate::Primitive::*;
        if primitives.len() > MAX_TRIANGLE_PRIMITIVES {
            return false;
        }
        let mut bytes = 0;
        let mut has_text = false;
        for primitive in primitives {
            match primitive {
                #[cfg(feature = "slug")]
                SlugGlyph(_) => has_text = true,
                #[cfg(feature = "slug")]
                VectorPath(_) | VectorPathWithBorder { .. } => {}
                Text(text) => {
                    has_text |= !text.content.is_empty();
                    bytes += text.content.len();
                    if bytes > MAX_BITMAP_TEXT_BYTES {
                        return false;
                    }
                }
                Quad(_)
                | Shadow(_)
                | Icon(_)
                | PushClip(_)
                | PushClipRounded(..)
                | PushSelectionPass(..)
                | PopClip
                | PushTransform(_)
                | PopTransform
                | PushLayer(_)
                | PopLayer
                | Backdrop(_)
                | BackdropWithShadow { .. }
                | Scrim(_) => {}
                _ => return false,
            }
        }
        has_text
    }

    // Both Slug lanes flush pending triangles and prepare their own draws.
    // Preserve each boundary without retaining glyph blobs or vector paths.
    fn triangle_input(primitive: &crate::Primitive) -> Option<&crate::Primitive> {
        match classify_primitive(primitive) {
            RenderLane::SlugGlyphs | RenderLane::VectorPath => None,
            _ => Some(primitive),
        }
    }

    fn matches(snapshot: &[Option<crate::Primitive>], primitives: &[crate::Primitive]) -> bool {
        snapshot.len() == primitives.len()
            && snapshot.iter().zip(primitives).all(|(cached, current)| {
                match (cached, Self::triangle_input(current)) {
                    (Some(a), Some(b)) => a.bitmap_key_eq(b),
                    (None, None) => true,
                    _ => false,
                }
            })
    }
}

/// Host-owned GPU and frame entry point (#175). Owns only the UI render
/// pipeline — no instance, no adapter, no device, no queue, no surface, no
/// window. Built once against the host's borrowed device, target format, and
/// declared color space; [`EmbeddedRenderer::render_into`] is then called
/// once per frame, recording into the host's own encoder and view.
#[derive(Debug)]
pub struct EmbeddedRenderer {
    /// The [`EmbeddedColorSpace`] the host built this renderer with (#506
    /// review round 8) — exposed via [`color_space`](Self::color_space) so
    /// a host can map it to [`mikui_color::BlendSpace`] for its own
    /// `WalkOptions::blend_space`, instead of guessing
    /// which space the disabled-dim bake must match.
    color_space: EmbeddedColorSpace,
    disabled_layer: Option<DisabledLayer>,
    #[cfg(not(target_arch = "wasm32"))]
    linear_layer: Option<super::disabled_layer::DisabledLayerCompositor>,
    ui_pipeline: wgpu::RenderPipeline,
    /// #511: shared bind-group layout for every clip-masked pipeline's
    /// single fragment-visible uniform buffer — mirrors
    /// `super::Renderer::clip_mask_bind_group_layout`'s own doc.
    clip_mask_bind_group_layout: wgpu::BindGroupLayout,
    /// #511: cached empty-[`ClipMask`] bind group, reused via a cheap
    /// `.clone()` for the common unclipped case — mirrors
    /// `super::Renderer::noop_clip_mask_bind_group`.
    noop_clip_mask_bind_group: wgpu::BindGroup,
    /// Analytic signed-distance pipeline for `Primitive::Shadow` (#481
    /// round 8) — present unconditionally, so a shadow renders the same way through this
    /// host-owned path as it does in the standalone [`super::Renderer`].
    shadow_pipeline: wgpu::RenderPipeline,
    /// Textured-quad pipeline for `Primitive::Image` (#321) — present
    /// unconditionally, like `shadow_pipeline` above, built through
    /// [`EmbeddedColorSpace::image_clip_masked_fragment_entry_point`] so a
    /// draw writes into the host's target the same way the triangle/shadow
    /// lanes do.
    image_pipeline: wgpu::RenderPipeline,
    /// Decode/upload/cache + host-texture registry backing `image_pipeline`
    /// (#321) — mirrors [`super::Renderer::image_textures`]. Held across
    /// frames (like that field) so neither the decoded-bytes cache nor a
    /// host's own [`EmbeddedRenderer::register_texture`] registrations
    /// clear on resize.
    image_textures: ImageTextures,
    target_format: wgpu::TextureFormat,
    /// One lazy full-resolution scratch texture, separate from #722's
    /// per-frame analytic shadow allocation counter.
    backdrop: Option<super::backdrop::BackdropBlur>,
    /// Built on the first scrim drawn over a readable target.
    scrim: Option<super::scrim::ScrimRenderer>,
    scrims_in_alpha: bool,
    // #250 production-seam feasibility only; absent from non-GPU-test builds.
    #[cfg(all(test, feature = "gpu-tests"))]
    pub(super) study_host_regions: bool,
    /// Software correctness replay of the bounded policy; never a public override.
    #[cfg(all(test, feature = "gpu-tests"))]
    pub(super) study_host_4k_replay: bool,
    #[cfg(all(test, feature = "gpu-tests"))]
    pub(super) study_host_timing: Option<std::sync::Arc<StudyPassTiming>>,
    /// Native Slug glyph + vector-path lane adapter (#234), present only
    /// under the `slug` feature. Built once against the host's borrowed
    /// device, target format, and the Slug-lane fragment entry point
    /// [`EmbeddedColorSpace::slug_fragment_entry_point`] picked for
    /// `color_space` — mirroring [`super::Renderer`]'s own `slug_adapter`
    /// field — so [`render_into`](Self::render_into) can drive
    /// `Primitive::SlugGlyph` / `Primitive::VectorPath` the same way the
    /// standalone path does. Off-feature builds never construct it (Phase 1
    /// triangle-lane-only behavior, unchanged).
    #[cfg(feature = "slug")]
    slug_adapter: SlugAdapter,
    /// The registered face component text routes through the Slug lane
    /// against, or `None` to keep every component `Primitive::Text` on the
    /// bitmap lane — mirrors [`super::Renderer::slug_font_id`]/
    /// [`super::Renderer::set_slug_font`] (#171 Part B.2). Set via
    /// [`EmbeddedRenderer::set_slug_font`]; `None` by default, so a host that
    /// never opts a font in stays byte-identical to the pre-#259 bitmap-only
    /// embedded path.
    #[cfg(feature = "slug")]
    slug_font_id: Option<FontId>,
    /// #434: the bold counterpart of `slug_font_id` — the registered face
    /// component text whose [`crate::types::TextStyle::weight`] resolved to
    /// [`crate::types::FontWeight::Bold`] routes through, or `None` to fall
    /// back to `slug_font_id`'s own (regular) face. Set via
    /// [`EmbeddedRenderer::set_slug_font_bold`]; `None` by default, same
    /// opt-in-only contract `slug_font_id` has.
    #[cfg(feature = "slug")]
    slug_font_id_bold: Option<FontId>,
    /// #434: the medium counterpart of `slug_font_id` — the registered face
    /// a themed `Button` label (always [`crate::types::FontWeight::Medium`],
    /// see `WgpuTheme::button_style`)
    /// routes through, or `None` to fall back to `slug_font_id`'s own
    /// (regular) face. Set via [`EmbeddedRenderer::set_slug_font_medium`];
    /// `None` by default, same opt-in-only contract `slug_font_id` has.
    #[cfg(feature = "slug")]
    slug_font_id_medium: Option<FontId>,
    /// Grid-fitting mode component text is laid out under on the Slug lane
    /// (#261) — mirrors [`super::Renderer::slug_hinting`]. Set via
    /// [`EmbeddedRenderer::set_slug_hinting`]; `HintingMode::None` by
    /// default, so a host that never opts in keeps byte-identical output.
    #[cfg(feature = "slug")]
    slug_hinting: HintingMode,
    /// Persistent Slug blob cache backing [`crate::slug_text::expand_slug_text`]
    /// — held across frames (like [`super::Renderer::slug_text_cache`]) so a
    /// warm cache never re-decodes or re-encodes an already-seen glyph.
    #[cfg(feature = "slug")]
    slug_text_cache: SlugBlobCache,
    triangle_geometry: Option<TriangleGeometry>,
    last_frame_memory: EmbeddedFrameMemory,
    #[cfg(all(feature = "slug", not(target_arch = "wasm32")))]
    last_frame_slug_prepare_time: std::time::Duration,
}

/// What [`EmbeddedRenderer`] borrows from its host for one draw: the host's
/// device and queue, the encoder it records into and the view it draws on.
/// The host keeps all four and submits the encoder itself.
pub struct EmbeddedFrame<'frame> {
    device: &'frame wgpu::Device,
    queue: &'frame wgpu::Queue,
    encoder: &'frame mut wgpu::CommandEncoder,
    view: &'frame wgpu::TextureView,
    target_size: (u32, u32),
    pub(super) timestamp_writes: Option<wgpu::RenderPassTimestampWrites<'frame>>,
    pub(super) backdrop_source: Option<&'frame wgpu::TextureView>,
    pub(super) layer_target: Option<&'frame wgpu::Texture>,
    pub(super) readable: bool,
}

impl<'frame> EmbeddedFrame<'frame> {
    /// A frame on `view`, which is `target_size` physical pixels large.
    pub fn new(
        device: &'frame wgpu::Device,
        queue: &'frame wgpu::Queue,
        encoder: &'frame mut wgpu::CommandEncoder,
        view: &'frame wgpu::TextureView,
        target_size: (u32, u32),
    ) -> Self {
        Self {
            device,
            queue,
            encoder,
            view,
            target_size,
            timestamp_writes: None,
            backdrop_source: None,
            layer_target: None,
            readable: false,
        }
    }
}

impl Backend for EmbeddedRenderer {
    type Frame<'frame> = EmbeddedFrame<'frame>;
    type Error = std::convert::Infallible;

    fn draw(
        &mut self,
        scene: &Scene,
        text: &dyn TextSystem,
        frame: Self::Frame<'_>,
    ) -> Result<(), Self::Error> {
        self.render_into_internal(
            frame.device,
            frame.queue,
            frame.encoder,
            frame.view,
            frame.target_size,
            scene,
            text,
            frame.timestamp_writes,
            frame.backdrop_source,
            frame.layer_target,
            frame.readable,
        );
        Ok(())
    }
}

impl EmbeddedRenderer {
    /// Build the UI pipeline against the host's borrowed `device`,
    /// `target_format` — the format of the texture view the host will later
    /// pass to [`render_into`](Self::render_into) — and `color_space`, which
    /// the host (not this renderer) decides; see the module docs' "Color
    /// space" section for why `target_format` alone is not enough. Always
    /// single-sampled (`sample_count = 1`): the embedded renderer has no
    /// owned MSAA attachment to resolve into, matching how the host's own
    /// frame target is whatever the host configured (ADR 0007's "borrowed,
    /// never owned" discipline — see the module docs).
    pub fn new(
        device: &wgpu::Device,
        target_format: wgpu::TextureFormat,
        color_space: EmbeddedColorSpace,
    ) -> Self {
        let clip_mask_bind_group_layout = build_clip_mask_bind_group_layout(device);
        let (noop_clip_mask_bind_group, noop_clip_mask_bytes) =
            build_clip_mask_bind_group_with_size(
                device,
                &clip_mask_bind_group_layout,
                &[],
                1.0,
                1.0,
            );
        let ui_pipeline = build_ui_pipeline_clip_masked(
            device,
            target_format,
            1,
            color_space.clip_masked_fragment_entry_point(),
            &clip_mask_bind_group_layout,
        );
        let shadow_pipeline = build_shadow_pipeline_clip_masked(
            device,
            target_format,
            1,
            color_space.shadow_clip_masked_fragment_entry_point(),
            &clip_mask_bind_group_layout,
        );
        let image_textures = ImageTextures::new(device);
        let image_pipeline = build_image_pipeline_clip_masked(
            device,
            target_format,
            1,
            image_textures.bind_group_layout(),
            color_space.image_clip_masked_fragment_entry_point(),
            &clip_mask_bind_group_layout,
        );
        #[cfg(feature = "slug")]
        let slug_adapter = SlugAdapter::with_fragment_entry_point_clip_masked(
            device,
            target_format,
            color_space.slug_fragment_entry_point(),
            color_space.slug_clip_masked_fragment_entry_point(),
            1,
            &clip_mask_bind_group_layout,
        );
        Self {
            color_space,
            disabled_layer: None,
            #[cfg(not(target_arch = "wasm32"))]
            linear_layer: None,
            ui_pipeline,
            clip_mask_bind_group_layout,
            noop_clip_mask_bind_group,
            shadow_pipeline,
            image_pipeline,
            image_textures,
            target_format,
            backdrop: None,
            scrim: None,
            scrims_in_alpha: false,
            #[cfg(all(test, feature = "gpu-tests"))]
            study_host_regions: false,
            #[cfg(all(test, feature = "gpu-tests"))]
            study_host_4k_replay: false,
            #[cfg(all(test, feature = "gpu-tests"))]
            study_host_timing: None,
            #[cfg(feature = "slug")]
            slug_adapter,
            #[cfg(feature = "slug")]
            slug_font_id: None,
            #[cfg(feature = "slug")]
            slug_font_id_bold: None,
            #[cfg(feature = "slug")]
            slug_font_id_medium: None,
            #[cfg(feature = "slug")]
            slug_hinting: HintingMode::None,
            #[cfg(feature = "slug")]
            slug_text_cache: SlugBlobCache::new(SlugConfig::new(16, 16, 1)),
            triangle_geometry: None,
            last_frame_memory: EmbeddedFrameMemory {
                noop_clip_mask_bytes,
                ..Default::default()
            },
            #[cfg(all(feature = "slug", not(target_arch = "wasm32")))]
            last_frame_slug_prepare_time: std::time::Duration::ZERO,
        }
    }

    /// Size of the scrim scratch, `None` while nothing has been allocated.
    #[cfg(all(test, feature = "gpu-tests"))]
    pub(super) fn scrim_scratch_size(&self) -> Option<(u32, u32)> {
        self.scrim.as_ref().and_then(|scrim| scrim.scratch_size())
    }

    /// The host target format this renderer's pipeline was built against.
    pub fn target_format(&self) -> wgpu::TextureFormat {
        self.target_format
    }

    /// The [`EmbeddedColorSpace`] this renderer was built with (#506
    /// review round 8) — the real space its own UI pipeline blends in,
    /// for a host to map onto [`mikui_color::BlendSpace`] when
    /// building its `WalkOptions`, instead of assuming
    /// one.
    pub fn color_space(&self) -> EmbeddedColorSpace {
        self.color_space
    }

    /// Last call's resource accounting, including current cache capacities.
    pub fn last_frame_memory(&self) -> EmbeddedFrameMemory {
        self.last_frame_memory
    }

    /// Fresh and reused triangle vertex bytes, zero before rendering or on an empty frame.
    pub fn last_frame_ui_vertex_bytes(&self) -> usize {
        (self.last_frame_memory.triangle_vertex_bytes
            + self.last_frame_memory.triangle_reused_bytes) as usize
    }

    /// Analytic shadow vertex buffer bytes allocated on the last frame.
    /// Includes shadows attached to glass panels, but no blur resources.
    /// Uses actual buffer sizes; excludes clip masks and driver overhead.
    /// Resets to zero on a frame without shadows, including an empty scene.
    pub fn last_frame_shadow_vertex_bytes(&self) -> u64 {
        self.last_frame_memory.shadow_vertex_bytes
    }

    /// Transient Slug draw buffers, zero before the first call or without Slug draws.
    #[cfg(feature = "slug")]
    pub fn last_frame_slug_bytes(&self) -> usize {
        self.last_frame_memory.slug_draw_bytes as usize
    }

    /// Curve, band and index bytes written by Slug preparations on the last frame.
    #[cfg(feature = "slug")]
    pub fn last_frame_slug_geometry_uploaded_bytes(&self) -> u64 {
        self.last_frame_memory.slug_geometry_uploaded_bytes
    }

    /// Allocated bytes of the distinct resident Slug arenas referenced by the last frame.
    #[cfg(feature = "slug")]
    pub fn last_frame_slug_geometry_resident_bytes(&self) -> u64 {
        self.last_frame_memory.slug_geometry_resident_bytes
    }

    /// CPU time spent inside Slug adapter preparation on the last frame.
    #[cfg(all(feature = "slug", not(target_arch = "wasm32")))]
    pub fn last_frame_slug_prepare_time(&self) -> std::time::Duration {
        self.last_frame_slug_prepare_time
    }

    /// Resident cache accounting. Active arena bytes are separate from
    /// the draw allocations returned by [`Self::last_frame_slug_bytes`].
    #[cfg(feature = "slug")]
    pub fn slug_geometry_cache_stats(&self) -> mikui_wgpu::GeometryCacheStats {
        self.slug_adapter.geometry_cache_stats()
    }

    /// Select the registered [`FontId`] component text (every widget renders
    /// through exactly one [`Primitive::Text`](crate::Primitive::Text) seam)
    /// should route through the Slug lane against, or `None` to keep the
    /// bitmap lane as the sole path — mirrors
    /// [`super::SurfaceRenderer::set_slug_font`]. Per glyph/run that still can't be
    /// drawn as Slug falls back to the bitmap lane automatically; the widget
    /// as a whole always renders.
    #[cfg(feature = "slug")]
    pub fn set_slug_font(&mut self, font_id: Option<FontId>) {
        self.slug_font_id = font_id;
    }

    /// Select the bold-weight counterpart of [`Self::set_slug_font`] — the
    /// registered face a `font-semibold`/`font-bold`-resolving
    /// [`crate::types::FontWeight::Bold`] run routes through, or `None` to
    /// fall back to `slug_font_id`'s own (regular) face. `font_id` must
    /// already be registered on whatever [`TextSystem`] the host's
    /// component text resolves through, same contract [`Self::set_slug_font`]
    /// has for the regular face.
    #[cfg(feature = "slug")]
    pub fn set_slug_font_bold(&mut self, font_id: Option<FontId>) {
        self.slug_font_id_bold = font_id;
    }

    /// Select the medium-weight counterpart of [`Self::set_slug_font`] —
    /// the registered face a themed `Button` label (always
    /// [`crate::types::FontWeight::Medium`]) routes through, or `None` to
    /// fall back to `slug_font_id`'s own (regular) face. `font_id` must
    /// already be registered on whatever [`TextSystem`] the host's
    /// component text resolves through, same contract [`Self::set_slug_font`]
    /// has for the regular face.
    #[cfg(feature = "slug")]
    pub fn set_slug_font_medium(&mut self, font_id: Option<FontId>) {
        self.slug_font_id_medium = font_id;
    }

    /// Select the grid-fitting mode component text is laid out under on the
    /// Slug lane (#261) — mirrors [`super::SurfaceRenderer::set_slug_hinting`].
    /// `HintingMode::None` (the default) keeps every existing host's render
    /// output byte-identical; opting into `Light` grid-fits glyph outlines
    /// for every subsequent frame.
    #[cfg(feature = "slug")]
    pub fn set_slug_hinting(&mut self, hinting: HintingMode) {
        self.slug_hinting = hinting;
    }

    /// Register a host-owned texture already in VRAM on this renderer's own
    /// borrowed [`Self::target_format`]-independent `device` (#321) —
    /// mirrors [`super::SurfaceRenderer::register_texture`]; see that method's own
    /// doc for the view-shape and color-space requirements
    /// (`D2`/non-multisampled/filterable-float, an sRGB-or-`*Srgb`-
    /// reinterpretation format). Returns the
    /// [`mikui_runtime::TextureHandle`] an `Image::from_texture` call
    /// embeds into the tree.
    pub fn register_texture(
        &mut self,
        device: &wgpu::Device,
        view: &wgpu::TextureView,
    ) -> mikui_runtime::TextureHandle {
        mikui_runtime::TextureHandle(self.image_textures.register_host_texture(device, view))
    }

    /// Drop a previously-registered texture's bind group (#321) — mirrors
    /// [`super::SurfaceRenderer::unregister_texture`]. A no-op if `handle` was
    /// never registered or was already unregistered.
    pub fn unregister_texture(&mut self, handle: mikui_runtime::TextureHandle) {
        self.image_textures.unregister_host_texture(handle.0);
    }

    /// Record the UI render pass for `scene` into the host's own `encoder`
    /// and `view`, loading the existing contents (`wgpu::LoadOp::Load`) so
    /// the host's already-drawn 3D scene survives underneath — this call
    /// never clears. Does not create an encoder, does not submit `queue`,
    /// and does not present; the host does all three exactly once per frame,
    /// around this call. `queue` is only used (under the `slug` feature) to
    /// upload this frame's Slug glyph / vector-path GPU resources — see
    /// `mikui_wgpu::SlugAdapter::prepare`.
    ///
    /// Drives the same ordered command stream [`super::SurfaceRenderer::render`]
    /// does (#234, see [`crate::scene::command`]): triangle-lane primitives
    /// (UI shapes, bitmap text, borders) and Slug-lane primitives
    /// (`Primitive::SlugGlyph` / `Primitive::VectorPath`, `slug` feature
    /// only) interleave in `Scene::primitives` order, each lane switch
    /// flushing the other so paint order holds. This legacy entry point
    /// skips backdrop interiors, preserving their shadows. Use
    /// [`render_into_with_backdrop`](Self::render_into_with_backdrop) to
    /// explicitly supply a sampleable host snapshot.
    ///
    /// `target_size` is the physical-pixel size of `view`'s underlying
    /// texture, used (like [`super::SurfaceRenderer::render`]) to derive the
    /// physical-pixels-per-logical-pixel ratio against `scene.viewport`
    /// (logical pixels, ADR 0006 §"Viewport units contract") for text/bitmap
    /// device-pixel snapping. The host, not this renderer, owns resize — it
    /// already knows its own target's size every frame.
    ///
    /// Linear layer markers are ignored by this legacy view entry point.
    /// Use [`Self::try_render_into`] for a typed refusal, or (on native)
    /// `render_into_with_layers` with an explicitly copyable host texture.
    ///
    /// A thin wrapper over [`render_into_timed`](Self::render_into_timed)
    /// with no timestamp writes — see that method if the host wants
    /// `wgpu` GPU-timestamp queries bracketing the UI work (#264).
    #[allow(clippy::too_many_arguments)] // every argument is load-bearing, borrowed host state (#234 added `queue`); same escape hatch as `components::button`.
    pub fn render_into(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        encoder: &mut wgpu::CommandEncoder,
        view: &wgpu::TextureView,
        target_size: (u32, u32),
        scene: &Scene,
        text_system: &dyn TextSystem,
    ) {
        self.render_into_timed(
            device,
            queue,
            encoder,
            view,
            target_size,
            scene,
            text_system,
            None,
        );
    }

    /// [`render_into`](Self::render_into) for a caller whose live target can
    /// also be sampled: [`Primitive::Scrim`](crate::Primitive::Scrim) then
    /// dims and blurs what is under it, instead of painting its flat
    /// fallback.
    ///
    /// `view` must be a single-sample attachment of
    /// [`Self::target_format`] whose texture has both `RENDER_ATTACHMENT` and
    /// `TEXTURE_BINDING` usage, `target_size` its full size. It is read and
    /// written in separate passes, so the caller must hold no open pass on it.
    /// A scene without a scrim records what `render_into` records and
    /// allocates nothing more.
    #[allow(clippy::too_many_arguments)]
    pub fn render_into_readable(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        encoder: &mut wgpu::CommandEncoder,
        view: &wgpu::TextureView,
        target_size: (u32, u32),
        scene: &Scene,
        text_system: &dyn TextSystem,
    ) {
        let mut frame = EmbeddedFrame::new(device, queue, encoder, view, target_size);
        frame.readable = true;
        let Ok(()) = Backend::draw(self, scene, text_system, frame);
    }

    /// Leave the mixing of a scrim's colour to whatever shows the target.
    /// Off by default.
    ///
    /// Where it is on, [`Self::render_into_readable`] blurs the page under a
    /// [`Primitive::Scrim`](crate::Primitive::Scrim) and multiplies the
    /// target's alpha by one minus the scrim's alpha, painting no colour.
    /// Nested scrims multiply; what is painted above a scrim is painted as
    /// usual. The host must then show the target as premultiplied values over
    /// an opaque layer of the scrim's colour, so every scrim of a frame must
    /// share one colour. A browser mixes translucent layers in the display's
    /// colour space, which a page cannot read, so only the browser can mix
    /// them as it mixes its own elements.
    ///
    /// Has no effect on a scrim painted as its flat fallback.
    pub fn set_scrims_in_alpha(&mut self, on: bool) {
        self.scrims_in_alpha = on;
    }

    /// Same as [`render_into`](Self::render_into), with optional GPU timestamp
    /// writes at the beginning and end of the UI work. Disabled layers can
    /// split that work across multiple passes.
    ///
    /// When `timestamp_writes` is `Some`, this method records its pass even
    /// on an empty `scene` (skipping the no-op early return
    /// [`render_into`](Self::render_into) takes) — a `wgpu::QuerySet` slot
    /// that's never written stays stale from whatever earlier frame last
    /// wrote it, which a host polling it every frame (or every *other*
    /// frame, double-buffered) must not silently accept as this frame's
    /// value. A zero-draw pass is otherwise a complete no-op
    /// (`wgpu::LoadOp::Load` / `wgpu::StoreOp::Store`, nothing drawn), so
    /// this never changes what ends up on screen.
    #[allow(clippy::too_many_arguments)] // every argument is load-bearing, borrowed host state (#234 added `queue`, #264 added `timestamp_writes`); same escape hatch as `components::button`.
    pub fn render_into_timed(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        encoder: &mut wgpu::CommandEncoder,
        view: &wgpu::TextureView,
        target_size: (u32, u32),
        scene: &Scene,
        text_system: &dyn TextSystem,
        timestamp_writes: Option<wgpu::RenderPassTimestampWrites<'_>>,
    ) {
        let mut frame = EmbeddedFrame::new(device, queue, encoder, view, target_size);
        frame.timestamp_writes = timestamp_writes;
        let Ok(()) = Backend::draw(self, scene, text_system, frame);
    }

    #[allow(clippy::too_many_arguments)]
    fn render_into_internal(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        encoder: &mut wgpu::CommandEncoder,
        view: &wgpu::TextureView,
        target_size: (u32, u32),
        scene: &Scene,
        text_system: &dyn TextSystem,
        timestamp_writes: Option<wgpu::RenderPassTimestampWrites<'_>>,
        backdrop_source: Option<&wgpu::TextureView>,
        layer_target: Option<&wgpu::Texture>,
        readable: bool,
    ) {
        #[cfg(target_arch = "wasm32")]
        let _ = layer_target;
        self.image_textures.begin_frame();
        #[cfg(all(feature = "slug", not(target_arch = "wasm32")))]
        let mut slug_prepare_time = std::time::Duration::ZERO;
        let (target_width, target_height) = target_size;
        let device_pixel_ratio = target_width as f32 / scene.viewport.width.max(1.0);
        // The clip scissor's own y-axis ratio (#374 review follow-up round
        // 3) — see `super::scissor_box_from_edges`'s doc comment for why
        // reusing `device_pixel_ratio` (width-derived) for the y-axis
        // drifts from where content actually lands once `target_width`/
        // `target_height` carry independent rounding.
        let device_pixel_ratio_y = target_height as f32 / scene.viewport.height.max(1.0);

        // #259: when a Slug font is selected, expand every component's
        // `Primitive::Text` into Slug + (per-run/per-glyph fallback) bitmap
        // primitives *before* command classification — mirrors
        // `Renderer::render`'s own `expanded_primitives` (#171 Part B.2).
        // With no font selected (the default) or the `slug` feature off,
        // `primitives` is exactly `scene.primitives` — byte-identical to the
        // pre-#259 bitmap-only embedded path.
        #[cfg(feature = "slug")]
        let slug_font_id = self.slug_font_id;
        #[cfg(feature = "slug")]
        let slug_font_id_bold = self.slug_font_id_bold;
        #[cfg(feature = "slug")]
        let slug_font_id_medium = self.slug_font_id_medium;
        // #441 review follow-up: gate on *any* registered weight, not just
        // the regular face — a bold/medium-only configuration (no regular
        // face registered) must still expand through Slug for the weight it
        // does have. Gating on `slug_font_id` alone previously made such a
        // configuration silently fall all the way back to bitmap text,
        // diverging from `WgpuLeafMeasure::measure_text_inner`'s own
        // Slug-based measurement for that same weight — truncating the
        // painted (wider, bitmap) text inside a box sized for the narrower
        // Slug metrics.
        #[cfg(feature = "slug")]
        let expanded_primitives = (slug_font_id.is_some()
            || slug_font_id_bold.is_some()
            || slug_font_id_medium.is_some()
            || text_system.has_system_fonts()
            || crate::slug_text::has_positioned_slug_text(&scene.primitives))
        .then(|| {
            crate::slug_text::expand_slug_text(
                &scene.primitives,
                slug_font_id,
                slug_font_id_bold,
                slug_font_id_medium,
                self.slug_hinting,
                device_pixel_ratio,
                text_system,
                &mut self.slug_text_cache,
            )
        });
        #[cfg(feature = "slug")]
        let primitives: &[crate::scene::Primitive] =
            expanded_primitives.as_deref().unwrap_or(&scene.primitives);
        #[cfg(not(feature = "slug"))]
        let primitives: &[crate::scene::Primitive] = &scene.primitives;

        // Count storage at creation. A prepared group may be cloned across
        // several draws, and the empty group is shared across frames too.
        let clip_mask_bytes = std::cell::Cell::new(0);
        let used_noop_clip_mask = std::cell::Cell::new(false);
        let prepare_mask = |mask: &ClipMask| {
            if mask.is_empty() {
                used_noop_clip_mask.set(true);
                return self.noop_clip_mask_bind_group.clone();
            }
            let (group, bytes) = build_clip_mask_bind_group_with_size(
                device,
                &self.clip_mask_bind_group_layout,
                mask,
                device_pixel_ratio,
                device_pixel_ratio_y,
            );
            clip_mask_bytes.set(clip_mask_bytes.get() + bytes);
            group
        };

        // Key after expansion so bitmap fallbacks and changes to run boundaries
        // participate in replay. Slug draws still use this frame's primitives.
        let revision = if TriangleGeometry::eligible(primitives) {
            text_system.bitmap_geometry_revision()
        } else {
            None
        };
        self.triangle_geometry.take_if(|cached| {
            Some(cached.revision) != revision
                || !cached.viewport.bitmap_key_eq(&scene.viewport)
                || cached.target_size != target_size
                || cached.readable != readable
                || !TriangleGeometry::matches(&cached.primitives, primitives)
        });
        let mut replay = self
            .triangle_geometry
            .as_ref()
            .map(|cached| cached.runs.iter());
        let mut runs = Vec::new();

        let build_triangles = |range: Range<usize>, transform: Option<ActiveTransform>| {
            let node_scale = transform.map_or(1.0, |t| t.affine.a.hypot(t.affine.b));
            let snapped = snap_stroked_quads(
                &primitives[range],
                device_pixel_ratio,
                device_pixel_ratio_y,
                transform.as_ref(),
            );
            let triangles = tessellate_primitives_with_scale(
                &snapped,
                text_system,
                device_pixel_ratio,
                node_scale,
            );
            let vertices = gui_vertices(
                &triangles,
                scene.viewport.width,
                scene.viewport.height,
                transform.as_ref(),
            );
            if vertices.is_empty() {
                return None;
            }
            let buffer = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
                label: Some("mikui-graphics Embedded UI Vertices"),
                contents: bytemuck::cast_slice(&vertices),
                usage: wgpu::BufferUsages::VERTEX,
            });
            Some((buffer, vertices.len() as u32))
        };
        let mut make_triangles =
            |range: Range<usize>,
             clip: super::ActiveClip,
             mask: ClipMask,
             transform: Option<ActiveTransform>| {
                // VERTEX-only buffers are immutable. Replacements never overwrite
                // data still referenced by earlier (even unsubmitted) commands.
                let (buffer, vertex_count) = if let Some(iter) = &mut replay {
                    iter.next().expect("identical primitive sequence").clone()
                } else {
                    let run = build_triangles(range, transform);
                    if revision.is_some() {
                        runs.push(run.clone());
                    }
                    run
                }?;
                let mask_bind_group = prepare_mask(&mask);
                Some(LaneDraw::Triangles {
                    buffer,
                    vertex_count,
                    clip,
                    mask_bind_group,
                })
            };

        // Without `slug`, vector commands disappear but the ordered lane
        // boundaries remain. Legacy calls skip backdrop interiors; a
        // supplied snapshot enables them in both feature lanes.
        let commands = build_render_commands(primitives, |primitive| {
            match classify_primitive(primitive) {
                // Unreadable target: the fallback quad, in scene order.
                RenderLane::Scrim if !readable => RenderLane::UiTriangles,
                lane => lane,
            }
        });
        #[cfg(feature = "slug")]
        let mut slug_draws = SlugDrawList::new(
            &self.slug_adapter,
            device,
            queue,
            [scene.viewport.width, scene.viewport.height],
            device_pixel_ratio,
        );
        let mut lane_draws: Vec<LaneDraw> = Vec::new();
        let composite_layers = (self.color_space == EmbeddedColorSpace::EncodedUnorm
            || layer_target.is_some())
            && commands
                .iter()
                .any(|command| matches!(command, RenderCommand::Layer(_)))
            && validate_layer_primitives(primitives).is_ok();
        // Where the pass has to be split, in scene order. A scrim is never
        // inside a layer: `validate_layer_primitives` refuses that.
        let mut breaks: Vec<(Range<usize>, PassBreak)> = Vec::new();
        let mut open_layer = None;
        let mut pending_triangles: Option<Range<usize>> = None;
        // #336: see `super::Renderer::render`'s own `clip_stack` for the
        // invariant this relies on (a `Clip` command never coalesces with
        // an adjacent drawable lane, so every primitive in one
        // `pending_triangles` flush was pushed under the same clip). Each
        // entry is already-physical `PhysEdges` — see
        // `super::apply_clip_primitive`'s own doc for why.
        let mut clip_stack: Vec<super::PhysEdges> = Vec::new();
        let mut clip_logical_stack: Vec<super::LogicalEdges> = Vec::new();
        // #511: the rounded-clip-mask counterpart to `clip_stack` above —
        // see `super::Renderer::render`'s own `mask_stack` for the split
        // rationale (rectangle containment vs. rounding tracked
        // separately).
        let mut mask_stack: Vec<ClipMask> = Vec::new();
        // #267: see `super::Renderer::render`'s own `transform_stack` for
        // the invariant this relies on — same per-range timing guarantee
        // `clip_stack` has above.
        let mut transform_stack: Vec<ActiveTransform> = Vec::new();
        for command in &commands {
            let range = command.primitives();
            match command {
                RenderCommand::UiTriangles(_) | RenderCommand::BitmapText(_) => {
                    pending_triangles = Some(match pending_triangles {
                        Some(open) => open.start..range.end,
                        None => range,
                    });
                }
                RenderCommand::Clip(_) => {
                    if let Some(open) = pending_triangles.take() {
                        lane_draws.extend(make_triangles(
                            open,
                            clip_stack.last().copied(),
                            mask_stack.last().cloned().unwrap_or_else(empty_clip_mask),
                            transform_stack.last().copied(),
                        ));
                    }
                    for primitive in &primitives[range] {
                        apply_clip_primitive(
                            primitive,
                            &mut clip_stack,
                            &mut clip_logical_stack,
                            device_pixel_ratio,
                            device_pixel_ratio_y,
                            target_width,
                            target_height,
                            transform_stack.last(),
                        );
                        apply_clip_mask_primitive(
                            primitive,
                            &mut mask_stack,
                            transform_stack.last(),
                        );
                    }
                }
                RenderCommand::Transform(_) => {
                    if let Some(open) = pending_triangles.take() {
                        lane_draws.extend(make_triangles(
                            open,
                            clip_stack.last().copied(),
                            mask_stack.last().cloned().unwrap_or_else(empty_clip_mask),
                            transform_stack.last().copied(),
                        ));
                    }
                    for primitive in &primitives[range] {
                        super::apply_transform_primitive(primitive, &mut transform_stack);
                    }
                }
                RenderCommand::SlugGlyphs(_) => {
                    // Flush any open triangle run so the Slug glyphs
                    // composite over exactly the primitives that preceded
                    // them — same invariant as `Renderer::render`.
                    if let Some(open) = pending_triangles.take() {
                        lane_draws.extend(make_triangles(
                            open,
                            clip_stack.last().copied(),
                            mask_stack.last().cloned().unwrap_or_else(empty_clip_mask),
                            transform_stack.last().copied(),
                        ));
                    }
                    // Without the `slug` feature `classify_primitive` never
                    // emits a `SlugGlyphs` command, so this arm cannot run.
                    #[cfg(feature = "slug")]
                    {
                        let glyphs = scene_slug_glyphs(&primitives[range], transform_stack.last());
                        #[cfg(not(target_arch = "wasm32"))]
                        let prepare_start = std::time::Instant::now();
                        let prepared = slug_draws.glyphs(&glyphs);
                        #[cfg(not(target_arch = "wasm32"))]
                        {
                            slug_prepare_time += prepare_start.elapsed();
                        }
                        if let Some(prepared) = prepared {
                            let mask = mask_stack.last().cloned().unwrap_or_else(empty_clip_mask);
                            let mask_bind_group = prepare_mask(&mask);
                            lane_draws.push(LaneDraw::Slug(
                                prepared,
                                clip_stack.last().copied(),
                                mask_bind_group,
                            ));
                        }
                    }
                }
                RenderCommand::VectorPath(_) => {
                    // Same lane-flush invariant as the `SlugGlyphs` arm
                    // above.
                    if let Some(open) = pending_triangles.take() {
                        lane_draws.extend(make_triangles(
                            open,
                            clip_stack.last().copied(),
                            mask_stack.last().cloned().unwrap_or_else(empty_clip_mask),
                            transform_stack.last().copied(),
                        ));
                    }
                    // Without the `slug` feature `classify_primitive` never
                    // emits a `VectorPath` command, so this arm cannot run.
                    #[cfg(feature = "slug")]
                    {
                        let paths = scene_vector_paths(&primitives[range]);
                        let (paints, rotation) = vector_path_paints(&paths, transform_stack.last());
                        #[cfg(not(target_arch = "wasm32"))]
                        let prepare_start = std::time::Instant::now();
                        let mask = mask_stack.last().cloned().unwrap_or_else(empty_clip_mask);
                        let prepared = slug_draws.paths(&paints, rotation, !mask.is_empty());
                        #[cfg(not(target_arch = "wasm32"))]
                        {
                            slug_prepare_time += prepare_start.elapsed();
                        }
                        if !prepared.is_empty() {
                            let mask_bind_group = prepare_mask(&mask);
                            lane_draws.extend(prepared.into_iter().map(|draw| {
                                LaneDraw::Slug(
                                    draw,
                                    clip_stack.last().copied(),
                                    mask_bind_group.clone(),
                                )
                            }));
                        }
                    }
                }
                RenderCommand::Image(_) => {
                    // `Image` (#321) uses the same lane-flush
                    // invariant as every other non-triangle arm, and the
                    // same per-primitive resolve/skip shape
                    // `super::Renderer::render`'s own `RenderCommand::Image`
                    // arm uses (a decode failure or an unregistered host
                    // handle skips just that one primitive, not the frame).
                    if let Some(open) = pending_triangles.take() {
                        lane_draws.extend(make_triangles(
                            open,
                            clip_stack.last().copied(),
                            mask_stack.last().cloned().unwrap_or_else(empty_clip_mask),
                            transform_stack.last().copied(),
                        ));
                    }
                    for primitive in &primitives[range] {
                        let crate::scene::Primitive::Image(placed) = primitive else {
                            continue;
                        };
                        let Some(bind_group) =
                            self.image_textures.resolve(device, queue, &placed.source)
                        else {
                            continue;
                        };
                        let buffer = image_vertex_buffer(
                            device,
                            placed,
                            scene.viewport.width,
                            scene.viewport.height,
                            transform_stack.last(),
                        );
                        let mask = mask_stack.last().cloned().unwrap_or_else(empty_clip_mask);
                        let mask_bind_group = prepare_mask(&mask);
                        lane_draws.push(LaneDraw::Image {
                            buffer,
                            bind_group: bind_group.clone(),
                            clip: clip_stack.last().copied(),
                            mask_bind_group,
                        });
                    }
                }
                RenderCommand::Shadow(_) | RenderCommand::Backdrop(_) => {
                    // Keep the existing shadow lane and #722 accounting.
                    // A supplied snapshot enables the separate blur boundary.
                    if let Some(open) = pending_triangles.take() {
                        lane_draws.extend(make_triangles(
                            open,
                            clip_stack.last().copied(),
                            mask_stack.last().cloned().unwrap_or_else(empty_clip_mask),
                            transform_stack.last().copied(),
                        ));
                    }
                    // Legacy calls retain their batched shadows. With blur,
                    // preserve each panel's own shadow/composite ordering.
                    let chunk_size = if backdrop_source.is_some() {
                        1
                    } else {
                        range.len().max(1)
                    };
                    for chunk in primitives[range].chunks(chunk_size) {
                        let vertices = shadow_vertices_for_range(
                            chunk,
                            scene.viewport.width,
                            scene.viewport.height,
                            device_pixel_ratio.min(device_pixel_ratio_y),
                            transform_stack.last(),
                        );
                        if let Some(buffer) = shadow_vertex_buffer(device, &vertices) {
                            let mask = mask_stack.last().cloned().unwrap_or_else(empty_clip_mask);
                            let mask_bind_group = prepare_mask(&mask);
                            lane_draws.push(LaneDraw::Shadow {
                                buffer,
                                vertex_count: vertices.len() as u32,
                                clip: clip_stack.last().copied(),
                                mask_bind_group,
                            });
                        }
                        if backdrop_source.is_some() {
                            for primitive in chunk {
                                // Match standalone coverage: the exterior-halo
                                // variant projects the active affine and both axes.
                                let (backdrop, transform, coverage_scale_y) = match primitive {
                                    crate::Primitive::Backdrop(backdrop) => (backdrop, None, None),
                                    crate::Primitive::BackdropWithShadow { backdrop, .. } => (
                                        backdrop,
                                        transform_stack.last().map(|t| t.affine),
                                        Some(device_pixel_ratio_y),
                                    ),
                                    _ => continue,
                                };
                                let mask =
                                    mask_stack.last().cloned().unwrap_or_else(empty_clip_mask);
                                let mask_bind_group = prepare_mask(&mask);
                                lane_draws.push(LaneDraw::Backdrop {
                                    backdrop: *backdrop,
                                    transform,
                                    coverage_scale_y,
                                    in_transform: !transform_stack.is_empty(),
                                    clip: clip_stack.last().copied(),
                                    mask_bind_group,
                                });
                            }
                        }
                    }
                }
                RenderCommand::Scrim(_) => {
                    if let Some(open) = pending_triangles.take() {
                        lane_draws.extend(make_triangles(
                            open,
                            clip_stack.last().copied(),
                            mask_stack.last().cloned().unwrap_or_else(empty_clip_mask),
                            transform_stack.last().copied(),
                        ));
                    }
                    for primitive in &primitives[range] {
                        let crate::scene::Primitive::Scrim(scrim) = primitive else {
                            continue;
                        };
                        let draw = ScrimDraw {
                            rect: transform_layer_rect(scrim.rect, transform_stack.last()),
                            color: scrim.color,
                            sigma: scrim.sigma,
                            clip: clip_stack.last().copied(),
                        };
                        if draw
                            .region([device_pixel_ratio, device_pixel_ratio_y], target_size)
                            .is_some()
                        {
                            breaks
                                .push((lane_draws.len()..lane_draws.len(), PassBreak::Scrim(draw)));
                        }
                    }
                }
                RenderCommand::Layer(_) => {
                    if let Some(open) = pending_triangles.take() {
                        lane_draws.extend(make_triangles(
                            open,
                            clip_stack.last().copied(),
                            mask_stack.last().cloned().unwrap_or_else(empty_clip_mask),
                            transform_stack.last().copied(),
                        ));
                    }
                    if composite_layers {
                        use crate::Primitive;

                        for primitive in &primitives[range] {
                            match primitive {
                                Primitive::PushLayer(marker) => {
                                    let rect =
                                        transform_layer_rect(marker.rect, transform_stack.last());
                                    let scissor = layer_scissor(
                                        rect,
                                        clip_stack.last().copied(),
                                        device_pixel_ratio,
                                        device_pixel_ratio_y,
                                        target_width,
                                        target_height,
                                    );
                                    open_layer = Some((lane_draws.len(), scissor, marker.opacity));
                                }
                                Primitive::PopLayer => {
                                    if let Some((start, scissor, opacity)) = open_layer.take() {
                                        if start < lane_draws.len() {
                                            breaks.push((
                                                start..lane_draws.len(),
                                                PassBreak::Layer(scissor, opacity),
                                            ));
                                        }
                                    }
                                }
                                _ => unreachable!("layer lane only contains layer markers"),
                            }
                        }
                    }
                }
            }
        }
        if let Some(open) = pending_triangles.take() {
            lane_draws.extend(make_triangles(
                open,
                clip_stack.last().copied(),
                mask_stack.last().cloned().unwrap_or_else(empty_clip_mask),
                transform_stack.last().copied(),
            ));
        }
        let mut memory = EmbeddedFrameMemory {
            image_texture_allocated_bytes: self.image_textures.allocated_bytes,
            image_texture_referenced_bytes: self.image_textures.referenced_bytes,
            image_cache_bytes: self.image_textures.cached_bytes,
            clip_mask_bytes: clip_mask_bytes.get(),
            noop_clip_mask_bytes: self.last_frame_memory.noop_clip_mask_bytes,
            used_noop_clip_mask: used_noop_clip_mask.get(),
            ..Default::default()
        };
        #[cfg(feature = "slug")]
        let slug_draws = {
            #[cfg(not(target_arch = "wasm32"))]
            let prepare_start = std::time::Instant::now();
            let prepared = slug_draws.finish();
            #[cfg(not(target_arch = "wasm32"))]
            let elapsed = prepare_start.elapsed();
            memory.slug_draw_bytes = prepared.memory_bytes();
            #[cfg(not(target_arch = "wasm32"))]
            if memory.slug_draw_bytes != 0 {
                // Include the deferred allocation, excluding accounting.
                slug_prepare_time += elapsed;
            }
            memory.slug_geometry_uploaded_bytes = prepared.geometry_uploaded_bytes();
            memory.slug_geometry_resident_bytes = prepared.resident_geometry_bytes();
            prepared
        };
        for draw in &lane_draws {
            match draw {
                LaneDraw::Triangles { buffer, .. } => memory.triangle_vertex_bytes += buffer.size(),
                LaneDraw::Shadow { buffer, .. } => memory.shadow_vertex_bytes += buffer.size(),
                LaneDraw::Image { buffer, .. } => memory.image_vertex_bytes += buffer.size(),
                LaneDraw::Backdrop { .. } => {}
                #[cfg(feature = "slug")]
                LaneDraw::Slug(..) => {}
            }
        }
        if self.triangle_geometry.is_some() {
            // Every run was replayed. Keep references out of fresh allocation and upload totals.
            memory.triangle_reused_bytes = std::mem::take(&mut memory.triangle_vertex_bytes);
            memory.triangle_cache_bytes = memory.triangle_reused_bytes;
        } else if let Some(revision) = revision {
            if (1..=MAX_TRIANGLE_BUFFER_BYTES).contains(&memory.triangle_vertex_bytes) {
                memory.triangle_cache_bytes = memory.triangle_vertex_bytes;
                self.triangle_geometry = Some(TriangleGeometry {
                    viewport: scene.viewport,
                    target_size,
                    readable,
                    revision,
                    primitives: primitives
                        .iter()
                        .map(|p| TriangleGeometry::triangle_input(p).cloned())
                        .collect(),
                    runs,
                });
            }
        }
        self.last_frame_memory = memory;

        #[cfg(all(feature = "slug", not(target_arch = "wasm32")))]
        {
            self.last_frame_slug_prepare_time = slug_prepare_time;
        }

        // A caller with no `timestamp_writes` keeps the original behavior:
        // nothing to draw means nothing to record at all. A caller WITH
        // `timestamp_writes` needs this pass recorded regardless — see this
        // method's own doc for why an unwritten query slot is worse than a
        // zero-draw pass.
        if lane_draws.is_empty() && breaks.is_empty() && timestamp_writes.is_none() {
            return;
        }

        if breaks
            .iter()
            .any(|(_, brk)| matches!(brk, PassBreak::Scrim(_)))
        {
            let scrim = self.scrim.get_or_insert_with(|| {
                ScrimRenderer::new(
                    device,
                    self.target_format,
                    1,
                    self.color_space == EmbeddedColorSpace::Linear,
                )
            });
            scrim.in_alpha = self.scrims_in_alpha;
            scrim.prepare(device, target_size);
        }
        let visible_layer = breaks
            .iter()
            .any(|(_, brk)| matches!(brk, PassBreak::Layer(Some(_), _)));

        if layer_target.is_none()
            && visible_layer
            && self
                .disabled_layer
                .as_ref()
                .is_none_or(|layer| layer.size != target_size)
        {
            self.disabled_layer = Some(DisabledLayer::new(device, self.target_format, target_size));
        }
        #[cfg(not(target_arch = "wasm32"))]
        if layer_target.is_some() && visible_layer {
            let layer = self.linear_layer.get_or_insert_with(|| {
                super::disabled_layer::DisabledLayerCompositor::new(
                    device,
                    self.target_format,
                    target_width,
                    target_height,
                    1,
                )
            });
            layer.resize(device, target_width, target_height);
            layer.ensure_layer_target(device);
            layer.ensure_backdrop_snapshot(device, (0, 0, target_width, target_height));
        }
        let draw_pass =
            |encoder: &mut wgpu::CommandEncoder,
             view: &wgpu::TextureView,
             draws: &[LaneDraw],
             load,
             timestamp_writes,
             composite: Option<(&DisabledLayer, ClipBox, wgpu::BindGroup)>| {
                #[cfg(all(test, feature = "gpu-tests"))]
                let timestamp_writes = self
                    .study_host_timing
                    .as_ref()
                    .map(|timing| timing.writes())
                    .or(timestamp_writes);
                let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                    label: Some("mikui-graphics Embedded UI Pass"),
                    color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                        view,
                        depth_slice: None,
                        resolve_target: None,
                        ops: wgpu::Operations {
                            load,
                            store: wgpu::StoreOp::Store,
                        },
                    })],
                    depth_stencil_attachment: None,
                    timestamp_writes,
                    occlusion_query_set: None,
                    multiview_mask: None,
                });
                if let Some((layer, (x, y, width, height), bind_group)) = composite {
                    pass.set_scissor_rect(x, y, width, height);
                    pass.set_pipeline(&layer.pipeline);
                    pass.set_bind_group(0, &bind_group, &[]);
                    pass.draw(0..3, 0..1);
                }
                for draw in draws {
                    // #336: see `super::draw_pass_segment`'s own note — every draw
                    // sets its own scissor rect explicitly, even back to the full
                    // target for an unclipped one, since the state persists across
                    // draws within this one pass.
                    let Some((x, y, width, height)) =
                        resolved_scissor(draw.clip(), target_width, target_height)
                    else {
                        continue;
                    };
                    pass.set_scissor_rect(x, y, width, height);
                    match draw {
                        LaneDraw::Backdrop { .. } => unreachable!("backdrop splits UI passes"),
                        LaneDraw::Triangles {
                            buffer,
                            vertex_count,
                            mask_bind_group,
                            ..
                        } => {
                            pass.set_pipeline(&self.ui_pipeline);
                            pass.set_bind_group(0, mask_bind_group, &[]);
                            pass.set_vertex_buffer(0, buffer.slice(..));
                            pass.draw(0..*vertex_count, 0..1);
                        }
                        #[cfg(feature = "slug")]
                        LaneDraw::Slug(prepared, _, mask_bind_group) => {
                            slug_draws.draw_clipped(&mut pass, prepared, mask_bind_group);
                        }
                        LaneDraw::Shadow {
                            buffer,
                            vertex_count,
                            mask_bind_group,
                            ..
                        } => {
                            pass.set_pipeline(&self.shadow_pipeline);
                            pass.set_bind_group(0, mask_bind_group, &[]);
                            pass.set_vertex_buffer(0, buffer.slice(..));
                            pass.draw(0..*vertex_count, 0..1);
                        }
                        LaneDraw::Image {
                            buffer,
                            bind_group,
                            mask_bind_group,
                            ..
                        } => {
                            pass.set_pipeline(&self.image_pipeline);
                            pass.set_bind_group(0, bind_group, &[]);
                            pass.set_bind_group(1, mask_bind_group, &[]);
                            pass.set_vertex_buffer(0, buffer.slice(..));
                            pass.draw(0..6, 0..1);
                        }
                    }
                }
            };

        if let Some(source) = backdrop_source {
            // This entry point is linear-only, so encoded disabled layers
            // never occur. All panels sample the SAME host snapshot; earlier
            // UI is ordered on the destination but never silently resampled.
            let mut start = 0;
            let mut reduced_frame = super::backdrop::ReducedBackdropFrame::default();
            for (index, draw) in lane_draws.iter().enumerate() {
                let LaneDraw::Backdrop {
                    backdrop,
                    transform,
                    coverage_scale_y,
                    in_transform,
                    clip,
                    mask_bind_group,
                } = draw
                else {
                    continue;
                };
                if start < index {
                    draw_pass(
                        encoder,
                        view,
                        &lane_draws[start..index],
                        wgpu::LoadOp::Load,
                        None,
                        None,
                    );
                }
                if let Some(scissor) = resolved_scissor(*clip, target_width, target_height) {
                    let blur = self.backdrop.as_ref().expect("backdrop resources prepared");
                    let target = super::backdrop::BackdropCompositeTarget {
                        source,
                        draw_target: view,
                        resolve_target: None,
                    };
                    let reduced = !in_transform
                        && coverage_scale_y.is_none()
                        && blur.try_composite_reduced(
                            &mut reduced_frame,
                            device,
                            encoder,
                            target,
                            backdrop,
                            device_pixel_ratio,
                            scissor,
                            &self.clip_mask_bind_group_layout,
                            mask_bind_group,
                        );
                    if !reduced {
                        blur.composite(
                            device,
                            encoder,
                            target,
                            backdrop,
                            *transform,
                            device_pixel_ratio,
                            *coverage_scale_y,
                            scissor,
                            mask_bind_group,
                            |_| {},
                        );
                    }
                }
                start = index + 1;
            }
            if start < lane_draws.len() {
                draw_pass(
                    encoder,
                    view,
                    &lane_draws[start..],
                    wgpu::LoadOp::Load,
                    None,
                    None,
                );
            }
            return;
        }

        #[cfg(not(target_arch = "wasm32"))]
        if let Some(target) = layer_target {
            // Every snapshot sees all preceding UI, including earlier layers.
            // The public texture seam validates the native flat-layer policy
            // before any draw preparation or encoder mutation.
            let mut start = 0;
            for (range, brk) in breaks {
                let PassBreak::Layer(scissor, opacity) = brk else {
                    unreachable!("a layer target is not sampled for scrims");
                };
                draw_pass(
                    encoder,
                    view,
                    &lane_draws[start..range.start],
                    wgpu::LoadOp::Load,
                    None,
                    None,
                );
                if let Some(scissor) = scissor {
                    let layer = self.linear_layer.as_ref().expect("visible layer storage");
                    draw_pass(
                        encoder,
                        layer.layer_view().expect("1x layer target"),
                        &lane_draws[range.clone()],
                        wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT),
                        None,
                        None,
                    );
                    layer.composite(device, encoder, target, view, scissor, opacity);
                }
                start = range.end;
            }
            draw_pass(
                encoder,
                view,
                &lane_draws[start..],
                wgpu::LoadOp::Load,
                None,
                None,
            );
            return;
        }

        // A single scratch target can be reused once each layer has been
        // blended over all earlier draws in scene order.
        let mut start = 0;
        let mut composite = None;
        let mut timestamp_writes = timestamp_writes;
        for (range, brk) in breaks {
            let beginning = timestamp_writes.as_mut().and_then(|writes| {
                let index = writes.beginning_of_pass_write_index.take()?;
                Some(wgpu::RenderPassTimestampWrites {
                    query_set: writes.query_set,
                    beginning_of_pass_write_index: Some(index),
                    end_of_pass_write_index: None,
                })
            });
            draw_pass(
                encoder,
                view,
                &lane_draws[start..range.start],
                wgpu::LoadOp::Load,
                beginning,
                // A layer that ended here lands under whatever comes next.
                composite.take(),
            );
            start = range.end;
            let (scissor, opacity) = match brk {
                PassBreak::Layer(scissor, opacity) => (scissor, opacity),
                PassBreak::Scrim(scrim) => {
                    let dpr = [device_pixel_ratio, device_pixel_ratio_y];
                    let region = scrim.region(dpr, target_size).expect("visible scrim");
                    self.scrim.as_ref().expect("prepared scrim").draw(
                        device,
                        encoder,
                        view,
                        view,
                        region,
                        dpr.map(|ratio| scrim.sigma * ratio),
                        scrim.color,
                    );
                    continue;
                }
            };
            if let Some(scissor) = scissor {
                let layer = self
                    .disabled_layer
                    .as_ref()
                    .expect("visible layer has scratch storage");
                draw_pass(
                    encoder,
                    &layer.view,
                    &lane_draws[range.clone()],
                    wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT),
                    None,
                    None,
                );
                let bind_group = if opacity == crate::scene_rules::READY_LAYER_OPACITY {
                    layer.bind_group.clone()
                } else {
                    DisabledLayer::bind_group(device, &layer.view, &layer.pipeline, opacity)
                };
                composite = Some((layer, scissor, bind_group));
            }
        }
        draw_pass(
            encoder,
            view,
            &lane_draws[start..],
            wgpu::LoadOp::Load,
            timestamp_writes.filter(|writes| {
                writes.beginning_of_pass_write_index.is_some()
                    || writes.end_of_pass_write_index.is_some()
            }),
            composite,
        );
    }
}

/// A point where the frame's main pass ends for another kind of pass.
enum PassBreak {
    /// The draws in the break's range composite as one group.
    Layer(Option<ClipBox>, f32),
    /// The target so far is dimmed and blurred. The range is empty.
    Scrim(ScrimDraw),
}

/// Scratch uses the host format so existing draw pipelines can render into
/// it in the same encoded color space as the live target.
#[derive(Debug)]
struct DisabledLayer {
    size: (u32, u32),
    view: wgpu::TextureView,
    bind_group: wgpu::BindGroup,
    pipeline: wgpu::RenderPipeline,
}

impl DisabledLayer {
    fn new(device: &wgpu::Device, format: wgpu::TextureFormat, size: (u32, u32)) -> Self {
        let view = device
            .create_texture(&wgpu::TextureDescriptor {
                label: Some("mikui-graphics Embedded Disabled Layer"),
                size: wgpu::Extent3d {
                    width: size.0,
                    height: size.1,
                    depth_or_array_layers: 1,
                },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format,
                usage: wgpu::TextureUsages::RENDER_ATTACHMENT
                    | wgpu::TextureUsages::TEXTURE_BINDING,
                view_formats: &[],
            })
            .create_view(&wgpu::TextureViewDescriptor::default());
        let shader = device.create_shader_module(wgpu::include_wgsl!("disabled_layer_1x.wgsl"));
        let pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("mikui-graphics Embedded Disabled Layer Composite"),
            layout: None,
            vertex: wgpu::VertexState {
                module: &shader,
                entry_point: Some("vs_fullscreen"),
                compilation_options: Default::default(),
                buffers: &[],
            },
            fragment: Some(wgpu::FragmentState {
                module: &shader,
                entry_point: Some("fs_composite_encoded"),
                compilation_options: Default::default(),
                targets: &[Some(wgpu::ColorTargetState {
                    format,
                    blend: Some(wgpu::BlendState::PREMULTIPLIED_ALPHA_BLENDING),
                    write_mask: wgpu::ColorWrites::ALL,
                })],
            }),
            primitive: Default::default(),
            depth_stencil: None,
            multisample: Default::default(),
            multiview_mask: None,
            cache: None,
        });
        let bind_group = Self::bind_group(
            device,
            &view,
            &pipeline,
            crate::scene_rules::READY_LAYER_OPACITY,
        );
        Self {
            size,
            view,
            bind_group,
            pipeline,
        }
    }

    fn bind_group(
        device: &wgpu::Device,
        view: &wgpu::TextureView,
        pipeline: &wgpu::RenderPipeline,
        opacity: f32,
    ) -> wgpu::BindGroup {
        let params = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("mikui-graphics Embedded Disabled Layer Parameters"),
            contents: bytemuck::cast_slice(&[0.0, 0.0, opacity, 0.0]),
            usage: wgpu::BufferUsages::UNIFORM,
        });
        device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("mikui-graphics Embedded Disabled Layer Bind Group"),
            layout: &pipeline.get_bind_group_layout(0),
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: wgpu::BindingResource::TextureView(view),
                },
                wgpu::BindGroupEntry {
                    binding: 5,
                    resource: params.as_entire_binding(),
                },
            ],
        })
    }
}

/// One frame's per-command GPU draw resource for [`EmbeddedRenderer`]
/// (#234), built before the render pass so it outlives the borrow — the
/// embedded parallel to [`super::LaneDraw`]. `Backdrop` is produced only
/// when the caller supplies an explicit host snapshot (see
/// [`EmbeddedRenderer::render_into_with_backdrop`]).
enum LaneDraw {
    Backdrop {
        backdrop: crate::Backdrop,
        transform: Option<crate::types::Affine2>,
        coverage_scale_y: Option<f32>,
        in_transform: bool,
        clip: super::ActiveClip,
        mask_bind_group: wgpu::BindGroup,
    },
    Triangles {
        buffer: wgpu::Buffer,
        vertex_count: u32,
        /// The clip active (#336) when this run's primitives were
        /// pushed, or `None` for an unclipped run.
        clip: super::ActiveClip,
        /// #511: the rounded-clip mask (#336's rectangular counterpart
        /// above handles containment; this handles rounding) active when
        /// this run's primitives were pushed — a no-op bind group for an
        /// unmasked run.
        mask_bind_group: wgpu::BindGroup,
    },
    #[cfg(feature = "slug")]
    Slug(SlugRun, super::ActiveClip, wgpu::BindGroup),
    /// One `RenderCommand::Shadow` run's draw resources (#481 round 8) —
    /// mirrors `super::LaneDraw::Shadow`.
    Shadow {
        buffer: wgpu::Buffer,
        vertex_count: u32,
        clip: super::ActiveClip,
        /// #511: see `Triangles::mask_bind_group`'s own doc.
        mask_bind_group: wgpu::BindGroup,
    },
    /// One `Image` primitive's draw resources (#321) — mirrors
    /// `super::LaneDraw::Image`. Needs no deferred GPU work at draw time,
    /// same reason that variant's own doc gives: it samples its own
    /// independent texture, not the frame, so it is fully prepared up
    /// front like `Triangles`/`Shadow`.
    Image {
        buffer: wgpu::Buffer,
        bind_group: wgpu::BindGroup,
        clip: super::ActiveClip,
        /// #511: see `Triangles::mask_bind_group`'s own doc.
        mask_bind_group: wgpu::BindGroup,
    },
}

impl LaneDraw {
    /// The clip (#336) this draw was recorded under — see
    /// `super::LaneDraw::clip`.
    fn clip(&self) -> super::ActiveClip {
        match self {
            LaneDraw::Backdrop { clip, .. }
            | LaneDraw::Triangles { clip, .. }
            | LaneDraw::Shadow { clip, .. }
            | LaneDraw::Image { clip, .. } => *clip,
            #[cfg(feature = "slug")]
            LaneDraw::Slug(_, clip, _) => *clip,
        }
    }
}

#[cfg(all(test, not(target_arch = "wasm32")))]
#[path = "embedded_budget_tests.rs"]
mod budget_tests;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn linear_color_space_always_passes_through_regardless_of_format() {
        // The regression this guards: the fragment entry point must be a
        // function of the explicit `EmbeddedColorSpace`, never of
        // `wgpu::TextureFormat::is_srgb()`. A linear float format like
        // `Rgba16Float` is NOT sRGB, but a host declaring it `Linear` (the
        // correct choice — see the module docs) must still get the
        // pass-through entry point, not the encode one a format-based
        // heuristic would have picked.
        assert_eq!(
            EmbeddedColorSpace::Linear.fragment_entry_point(),
            "fs_ui_triangles"
        );
    }

    #[test]
    fn encoded_unorm_color_space_always_applies_the_oetf() {
        assert_eq!(
            EmbeddedColorSpace::EncodedUnorm.fragment_entry_point(),
            "fs_ui_triangles_encode_srgb"
        );
    }

    #[test]
    fn ui_triangles_wgsl_parses_and_validates() {
        // Static naga validation catches a typo in either fragment entry
        // point (mirrors `present_wgsl_parses_and_validates` in
        // `render::mod`), independent of the `gpu-tests` adapter gate.
        use wgpu::naga;
        let module = naga::front::wgsl::parse_str(include_str!("ui_triangles.wgsl"))
            .expect("ui_triangles.wgsl must parse");
        let mut validator = naga::valid::Validator::new(
            naga::valid::ValidationFlags::all(),
            naga::valid::Capabilities::all(),
        );
        validator
            .validate(&module)
            .expect("ui_triangles.wgsl must pass naga validation");
    }

    // ---- #321: the Image-lane entry-point pick. Unlike the triangle
    // lane's `fragment_entry_point` above, real dispatch always selects
    // through this clip-masked method (there is no plain unmasked
    // counterpart to begin with — `build_image_pipeline_clip_masked` is
    // the only pipeline builder `EmbeddedRenderer::new` calls), so this is
    // tested directly rather than kept `#[cfg(test)]`-only.

    #[test]
    fn image_clip_masked_fragment_entry_point_follows_the_color_space() {
        assert_eq!(
            EmbeddedColorSpace::Linear.image_clip_masked_fragment_entry_point(),
            "fs_image_clip_masked"
        );
        assert_eq!(
            EmbeddedColorSpace::EncodedUnorm.image_clip_masked_fragment_entry_point(),
            "fs_image_clip_masked_encode_srgb"
        );
    }

    // ---- GPU acceptance tests (#175): the host-embedding contract end to end.
    //
    // Reuses the #106 surfaceless offscreen harness to stand in for "the
    // host's device/queue/target" — `OffscreenRenderer` already exposes
    // exactly the borrowed `device()` / `queue()` / `view()` / `format()`
    // triple a real host would hand `EmbeddedRenderer`. Gated on `gpu-tests`
    // only — the triangle lane has no `slug` dependency. The Slug/vector-path
    // lane's own acceptance tests (#234) live in the nested `slug_lane`
    // module below, dual-gated on `gpu-tests` + `slug` the same way
    // `render::slug_gpu` and friends are.
    #[cfg(feature = "gpu-tests")]
    mod gpu {
        use crate::render::embedded::{EmbeddedColorSpace, EmbeddedRenderer};
        use crate::render::offscreen::OffscreenRenderer;
        use crate::Scene;
        use mikui_text::BitmapTextSystem;

        fn host(width: u32, height: u32) -> OffscreenRenderer {
            OffscreenRenderer::new(width, height).expect(
                "offscreen adapter/device must be available on the CI Vulkan/Lavapipe runner",
            )
        }

        /// Read the RGBA8 texel at `(x, y)` out of a tightly-packed
        /// `read_rgba()` buffer of the given `width`.
        fn pixel_at(rgba: &[u8], width: u32, x: u32, y: u32) -> [u8; 4] {
            let idx = ((y * width + x) * 4) as usize;
            [rgba[idx], rgba[idx + 1], rgba[idx + 2], rgba[idx + 3]]
        }

        fn assert_close(actual: [u8; 4], expected: [u8; 4], tolerance: u8, what: &str) {
            for channel in 0..4 {
                let diff = actual[channel].abs_diff(expected[channel]);
                assert!(
                    diff <= tolerance,
                    "{what}: channel {channel} was {} (expected ~{}, tolerance {tolerance})",
                    actual[channel],
                    expected[channel]
                );
            }
        }

        #[test]
        fn render_into_leaves_untouched_pixels_alone_and_alpha_blends_covered_ones() {
            // `OffscreenRenderer::format()` is `Rgba8Unorm` — a plain non-sRGB
            // UNORM store, so this is `EmbeddedColorSpace::EncodedUnorm`.
            let size = 64u32;
            let host = host(size, size);

            // Simulate "the host already drew its 3D scene into this frame":
            // clear to a known non-UI color first.
            host.clear(wgpu::Color {
                r: 1.0,
                g: 0.0,
                b: 0.0,
                a: 1.0,
            });
            let before = host.read_rgba().expect("baseline readback");
            assert!(
                before.chunks_exact(4).all(|px| px == [255, 0, 0, 255]),
                "precondition: host content is the solid red clear"
            );

            // A partial, translucent quad covering only the left half of the
            // target — proves two things at once: pixels the quad never
            // touches must survive `LoadOp::Load` byte-for-byte (the
            // preservation contract), and pixels it does cover must show a
            // real alpha-blended composite, not a full overwrite (the
            // draw-on-top contract) — an opaque, full-viewport quad (the
            // original version of this test) could not distinguish "loads
            // then blends" from "clears then overwrites".
            let mut scene = Scene::new(crate::Size::new(size as f32, size as f32));
            scene.push(crate::Primitive::Quad(crate::Quad {
                rect: crate::Rect::new(
                    crate::Point::new(0.0, 0.0),
                    crate::Size::new(size as f32 / 2.0, size as f32),
                ),
                fill: crate::Color::rgba(0.0, 1.0, 0.0, 0.5),
                corner_radii: crate::CornerRadii::all(0.0),
                stroke: None,
            }));

            // One encoder, one submission — the host's — carrying both the
            // (already-recorded) host content and mikui's UI pass.
            let mut embedded = EmbeddedRenderer::new(
                host.device(),
                host.format(),
                EmbeddedColorSpace::EncodedUnorm,
            );
            let mut encoder =
                host.device()
                    .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                        label: Some("host+mikui embedded test encoder"),
                    });
            embedded.render_into(
                host.device(),
                host.queue(),
                &mut encoder,
                host.view(),
                (size, size),
                &scene,
                &BitmapTextSystem::new(),
            );
            host.queue().submit(Some(encoder.finish()));

            let after = host.read_rgba().expect("post-UI readback");

            // Untouched: a pixel well inside the right (uncovered) half must
            // be byte-identical to the host's pristine clear — `LoadOp::Load`
            // preserved it, nothing re-cleared or overwrote it.
            let untouched = pixel_at(&after, size, (size * 3) / 4, size / 2);
            assert_eq!(
                untouched,
                [255, 0, 0, 255],
                "a pixel outside the UI quad must survive untouched"
            );

            // Blended: a pixel inside the covered (left) half must be the
            // 50%-alpha "over" composite of the UI's green onto the host's
            // red — half red, half green, full coverage alpha — not a flat
            // overwrite and not the untouched red.
            let covered = pixel_at(&after, size, size / 4, size / 2);
            assert_close(
                covered,
                [128, 128, 0, 255],
                2,
                "blended pixel under the UI quad",
            );
        }

        /// A solid-color, fully-opaque `Rgba8UnormSrgb` 1x1 texture view —
        /// the host-registered-texture source path's input. Pure 0/255
        /// channel values round-trip exactly through the sRGB transfer
        /// function (it fixes both endpoints — see `render::image_gpu`'s
        /// own `solid_color_view` doc), so this test can assert exact
        /// readback bytes without reasoning about the curve in between.
        fn solid_color_view(
            device: &wgpu::Device,
            queue: &wgpu::Queue,
            color: [u8; 4],
        ) -> wgpu::TextureView {
            let size = wgpu::Extent3d {
                width: 1,
                height: 1,
                depth_or_array_layers: 1,
            };
            let texture = device.create_texture(&wgpu::TextureDescriptor {
                label: Some("embedded image GPU test solid color texture"),
                size,
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: wgpu::TextureFormat::Rgba8UnormSrgb,
                usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
                view_formats: &[],
            });
            queue.write_texture(
                wgpu::TexelCopyTextureInfo {
                    texture: &texture,
                    mip_level: 0,
                    origin: wgpu::Origin3d::ZERO,
                    aspect: wgpu::TextureAspect::All,
                },
                &color,
                wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(4),
                    rows_per_image: Some(1),
                },
                size,
            );
            texture.create_view(&wgpu::TextureViewDescriptor::default())
        }

        /// #321: `Image` is now wired into `EmbeddedRenderer::render_into`,
        /// mirroring `render_into_leaves_untouched_pixels_alone_and_alpha_
        /// blends_covered_ones` above for the triangle lane — a left-half-
        /// only `Primitive::Image` proves both the preservation contract
        /// (the untouched right half survives `LoadOp::Load` byte-for-byte)
        /// and the draw-on-top contract (the covered left half shows the
        /// registered texture's own color, not a stale/absent draw), and
        /// also exercises `EmbeddedRenderer::register_texture` end to end
        /// — the host-owned counterpart to `super::Renderer::register_texture`
        /// this issue added.
        #[test]
        fn render_into_draws_a_registered_host_image_over_the_left_half_only() {
            // `OffscreenRenderer::format()` is `Rgba8Unorm` — a plain non-sRGB
            // UNORM store, so this is `EmbeddedColorSpace::EncodedUnorm`,
            // same as the triangle-lane test above.
            let size = 64u32;
            let host = host(size, size);
            host.clear(wgpu::Color::BLACK);

            let mut embedded = EmbeddedRenderer::new(
                host.device(),
                host.format(),
                EmbeddedColorSpace::EncodedUnorm,
            );
            let view = solid_color_view(host.device(), host.queue(), [0, 255, 0, 255]);
            let handle = embedded.register_texture(host.device(), &view);

            let mut scene = Scene::new(crate::Size::new(size as f32, size as f32));
            scene.push(crate::Primitive::Image(crate::scene::PlacedImage {
                rect: crate::Rect::new(
                    crate::Point::new(0.0, 0.0),
                    crate::Size::new(size as f32 / 2.0, size as f32),
                ),
                uv_min: [0.0, 0.0],
                uv_max: [1.0, 1.0],
                corner_radii: crate::CornerRadii::all(0.0),
                source: crate::scene::ImageSource::Host(handle.0),
            }));

            let mut encoder =
                host.device()
                    .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                        label: Some("host+mikui embedded image test encoder"),
                    });
            embedded.render_into(
                host.device(),
                host.queue(),
                &mut encoder,
                host.view(),
                (size, size),
                &scene,
                &BitmapTextSystem::new(),
            );
            host.queue().submit(Some(encoder.finish()));

            let after = host.read_rgba().expect("post-image readback");

            let untouched = pixel_at(&after, size, (size * 3) / 4, size / 2);
            assert_eq!(
                untouched,
                [0, 0, 0, 255],
                "a pixel outside the Image's box must survive the host's clear untouched"
            );

            let covered = pixel_at(&after, size, size / 4, size / 2);
            assert_close(
                covered,
                [0, 255, 0, 255],
                2,
                "a pixel inside the Image's box must show the registered texture's own color",
            );

            embedded.unregister_texture(handle);
        }

        /// #267 review follow-up (bug 1): a zero-radius `Quad`'s fill rect
        /// and its 4 straight stroke-band strips used to draw as separate
        /// hard-edged geometry sharing the fill's own outer boundary — two
        /// independently alpha-blended draws of that shared region compound
        /// a transform's opacity instead of applying it once. Reproduced
        /// exactly as the review described: an opaque fill+stroke `Quad`
        /// under node opacity 0.5 read border alpha ~0.75 (two compounded
        /// 50% draws), while the fill-only interior read the correct 0.5.
        #[test]
        fn render_into_a_sharp_cornered_stroked_quad_applies_opacity_once_not_twice_at_the_border()
        {
            let size = 64u32;
            let host = host(size, size);
            host.clear(wgpu::Color::BLACK);

            let mut scene = Scene::new(crate::Size::new(size as f32, size as f32));
            scene.push_transform(crate::scene::NodeTransform {
                pivot: crate::Point::new(size as f32 / 2.0, size as f32 / 2.0),
                rotation: 0.0,
                scale: 1.0,
                opacity: 0.5,
            });
            scene.push(crate::Primitive::Quad(crate::Quad {
                rect: crate::Rect::new(crate::Point::new(8.0, 8.0), crate::Size::new(48.0, 48.0)),
                fill: crate::Color::rgba(1.0, 0.0, 0.0, 1.0),
                corner_radii: crate::CornerRadii::all(0.0),
                stroke: Some(crate::Stroke {
                    color: crate::Color::rgba(0.0, 1.0, 0.0, 1.0),
                    width: 6.0,
                }),
            }));
            scene.pop_transform();

            let mut embedded = EmbeddedRenderer::new(
                host.device(),
                host.format(),
                EmbeddedColorSpace::EncodedUnorm,
            );
            let mut encoder =
                host.device()
                    .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                        label: Some("sharp-cornered opacity test encoder"),
                    });
            embedded.render_into(
                host.device(),
                host.queue(),
                &mut encoder,
                host.view(),
                (size, size),
                &scene,
                &BitmapTextSystem::new(),
            );
            host.queue().submit(Some(encoder.finish()));

            let after = host.read_rgba().expect("post-UI readback");

            // Interior: well inside the fill, away from the 6px stroke band
            // (rect spans [8, 56), stroke band occupies the outer 6px on
            // every side, so the fill-only interior is [14, 50)) — 50% red
            // over black.
            let interior = pixel_at(&after, size, 32, 32);
            assert_close(
                interior,
                [128, 0, 0, 255],
                4,
                "fill interior at node opacity 0.5",
            );

            // Border: the middle of the top edge's 6px stroke band (y in
            // [8, 14)), sampled at y=11 (3px of margin from both the
            // band's own outer edge at y=8 and its inner edge at y=14 — the
            // ~1-physical-pixel-wide AA feather sits right on each of
            // those, never in the middle), x=32 (far from any corner) —
            // 50% green over black, applied exactly once. Under the
            // pre-fix bug, this would compound to ~75% coverage (two
            // independent 50%-opacity draws of the same region), reading
            // roughly [0, 191, 0, 255] instead.
            let border = pixel_at(&after, size, 32, 11);
            assert_close(
                border,
                [0, 128, 0, 255],
                6,
                "stroke border at node opacity 0.5, applied exactly once (not compounded)",
            );
        }

        /// #267 review follow-up (bug 2): a rounded `Quad`'s AA feather
        /// padding is a fixed 1-logical-pixel margin computed *before* the
        /// active transform's own scale is applied to the vertex position —
        /// so a scaled-down node shrinks that already-fixed padding right
        /// along with the shape, clipping away screen pixels that should
        /// still get real partial coverage (not a quantization error — no
        /// geometry is rasterized there at all). Reproduced at scale 0.1:
        /// a probe pixel 0.3 physical pixels past the scaled-down edge,
        /// which should read ~20% coverage, used to read pure background
        /// (the old margin only reached 0.1 physical pixels past the edge).
        #[test]
        fn render_into_a_scaled_down_rounded_quad_does_not_clip_its_aa_fringe() {
            let size = 64u32;
            let host = host(size, size);
            host.clear(wgpu::Color::BLACK);

            // Local (pre-transform) rect: a 202x202 square, right/bottom
            // edge at local x/y = 202.0. Scaled by 0.1 about its own
            // top-left corner (pivot (0,0), so `position = 0.1 * point`
            // exactly — see `Affine2::around_pivot`), the right/bottom
            // edge lands at screen x/y = 20.2. A small corner radius (4
            // local units, far smaller than the 202-unit rect) keeps this
            // a straight-edge test well away from either corner: at the
            // probe point below, the rounded SDF reduces to the plain box
            // distance exactly, independent of the radius.
            let mut scene = Scene::new(crate::Size::new(size as f32, size as f32));
            scene.push_transform(crate::scene::NodeTransform {
                pivot: crate::Point::new(0.0, 0.0),
                rotation: 0.0,
                scale: 0.1,
                opacity: 1.0,
            });
            scene.push(crate::Primitive::Quad(crate::Quad {
                rect: crate::Rect::new(crate::Point::new(0.0, 0.0), crate::Size::new(202.0, 202.0)),
                fill: crate::Color::rgba(1.0, 1.0, 1.0, 1.0),
                corner_radii: crate::CornerRadii::all(4.0),
                stroke: None,
            }));
            scene.pop_transform();

            let mut embedded = EmbeddedRenderer::new(
                host.device(),
                host.format(),
                EmbeddedColorSpace::EncodedUnorm,
            );
            let mut encoder =
                host.device()
                    .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                        label: Some("scaled-down AA fringe test encoder"),
                    });
            embedded.render_into(
                host.device(),
                host.queue(),
                &mut encoder,
                host.view(),
                (size, size),
                &scene,
                &BitmapTextSystem::new(),
            );
            host.queue().submit(Some(encoder.finish()));

            let after = host.read_rgba().expect("post-UI readback");

            // Deep interior (screen (10, 10), well inside the scaled-down
            // edge at 20.2): must be fully covered white, confirming the
            // shape itself rendered.
            let interior = pixel_at(&after, size, 10, 10);
            assert_close(
                interior,
                [255, 255, 255, 255],
                4,
                "deep interior is solid white",
            );

            // Well past the new margin (screen (24, 10), >= 1 physical
            // pixel beyond the edge at 20.2): must be pure background,
            // confirming the fix doesn't leak the fill arbitrarily far
            // past the true edge.
            let far_outside = pixel_at(&after, size, 24, 10);
            assert_eq!(
                far_outside,
                [0, 0, 0, 255],
                "well past both the old and new margin must stay pure background"
            );

            // The probe: fragment (20, 10)'s center sits at continuous
            // (20.5, 10.5) — 0.3 physical pixels past the true edge at
            // 20.2. The old, unscaled 1-logical-pixel margin only reached
            // 0.1 physical pixels past the edge at this scale, so this
            // fragment had no rasterized geometry at all (pure background).
            // The fix's scale-aware margin reaches a full physical pixel
            // past the edge, comfortably covering this point — it should
            // read a real partial-coverage blend (computed ~20% white over
            // black, ~51/255), clearly between pure background and pure
            // fill, not pinned exactly (GPU rasterization/AA specifics can
            // shift the precise value a little; what the pre-fix bug
            // cannot produce under any rasterization is "clearly
            // non-background").
            let probe = pixel_at(&after, size, 20, 10);
            assert!(
                probe[0] > 15 && probe[0] < 150,
                "a pixel just past the old (too-small) margin but within the fixed one \
                 must show a real partial-coverage blend, not pure background: got {probe:?}"
            );
        }

        #[test]
        fn render_into_leaves_content_untouched_on_an_empty_scene() {
            let size = 32u32;
            let host = host(size, size);
            host.clear(wgpu::Color::BLACK);
            let before = host.read_rgba().expect("baseline readback");

            let mut embedded = EmbeddedRenderer::new(
                host.device(),
                host.format(),
                EmbeddedColorSpace::EncodedUnorm,
            );
            let mut encoder =
                host.device()
                    .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                        label: Some("host+mikui embedded empty-scene test encoder"),
                    });
            let scene = Scene::new(crate::Size::new(size as f32, size as f32));
            embedded.render_into(
                host.device(),
                host.queue(),
                &mut encoder,
                host.view(),
                (size, size),
                &scene,
                &BitmapTextSystem::new(),
            );
            host.queue().submit(Some(encoder.finish()));

            let after = host.read_rgba().expect("post-UI readback");
            assert_eq!(
                after, before,
                "an empty scene must leave the host's already-drawn content untouched"
            );
        }

        /// #336 GPU acceptance test: a `PushClip`/`PopClip` bracket must
        /// actually restrict the GPU scissor rect for the primitives inside
        /// it, and the scissor must not leak past the matching `PopClip` —
        /// the two failure modes a CPU-only (`Scene::primitives`-level) test
        /// cannot distinguish from a real fix. Drives `EmbeddedRenderer`
        /// directly — the production windowed `Renderer::render` shares the
        /// exact same `clip_stack` / `draw_pass_segment` /
        /// `apply_clip_primitive` / `resolved_scissor` machinery
        /// (`render::mod`), so this exercises that machinery too.
        #[test]
        fn push_clip_pop_clip_bracket_restricts_the_gpu_scissor_rect() {
            let size = 64u32;
            let host = host(size, size);

            // The host's own content: a solid red clear, standing in for
            // "whatever a sibling below the ScrollArea already painted".
            host.clear(wgpu::Color {
                r: 1.0,
                g: 0.0,
                b: 0.0,
                a: 1.0,
            });

            let half = size as f32 / 2.0;
            let mut scene = Scene::new(crate::Size::new(size as f32, size as f32));
            // Bracket a full-target opaque green quad to the top half only —
            // the `ScrollArea`'s own box in #336's real usage.
            scene.push_clip(crate::Rect::new(
                crate::Point::new(0.0, 0.0),
                crate::Size::new(size as f32, half),
            ));
            scene.push(crate::Primitive::Quad(crate::Quad {
                rect: crate::Rect::new(
                    crate::Point::new(0.0, 0.0),
                    crate::Size::new(size as f32, size as f32),
                ),
                fill: crate::Color::rgba(0.0, 1.0, 0.0, 1.0),
                corner_radii: crate::CornerRadii::all(0.0),
                stroke: None,
            }));
            scene.pop_clip();
            // An unclipped quad in the bottom half, painted after the clip
            // scope closes — stands in for the sibling below the
            // `ScrollArea`, which must still paint normally.
            scene.push(crate::Primitive::Quad(crate::Quad {
                rect: crate::Rect::new(
                    crate::Point::new(4.0, half + 4.0),
                    crate::Size::new(10.0, 10.0),
                ),
                fill: crate::Color::rgba(0.0, 0.0, 1.0, 1.0),
                corner_radii: crate::CornerRadii::all(0.0),
                stroke: None,
            }));

            let mut embedded = EmbeddedRenderer::new(
                host.device(),
                host.format(),
                EmbeddedColorSpace::EncodedUnorm,
            );
            let mut encoder =
                host.device()
                    .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                        label: Some("host+mikui embedded clip-scope test encoder"),
                    });
            embedded.render_into(
                host.device(),
                host.queue(),
                &mut encoder,
                host.view(),
                (size, size),
                &scene,
                &BitmapTextSystem::new(),
            );
            host.queue().submit(Some(encoder.finish()));

            let after = host.read_rgba().expect("post-UI readback");

            // Inside the clip scope: the green quad painted normally.
            let inside_clip = pixel_at(&after, size, size / 2, size / 4);
            assert_eq!(
                inside_clip,
                [0, 255, 0, 255],
                "the clipped quad must still paint inside its own clip rect"
            );

            // Below the clip scope, outside the small unclipped quad: this
            // is the actual fix under test. Without the scissor rect
            // actually applied, the full-target green quad would paint
            // here too, overwriting the host's red clear exactly the way
            // scrolled-past content overlaps a sibling below a `ScrollArea`
            // (#336).
            let below_clip = pixel_at(&after, size, size - 4, size - 4);
            assert_eq!(
                below_clip,
                [255, 0, 0, 255],
                "content bracketed by PushClip/PopClip must not paint past its \
                 own clip rect, onto whatever sits below it"
            );

            // The unclipped quad painted after `PopClip` must still paint —
            // proves the scissor rect is reset back to the full target (or
            // whatever clip is actually active) rather than leaking the
            // just-closed scope onto later, unrelated draws.
            let small_quad_pixel = pixel_at(&after, size, 8, (half as u32) + 8);
            assert_eq!(
                small_quad_pixel,
                [0, 0, 255, 255],
                "a draw after PopClip must not inherit the just-closed scope's scissor rect"
            );
        }

        // ---- #263: `last_frame_ui_vertex_bytes` — the GPU-memory estimate
        // a host (e.g. `examples/host-embed-wgpu`) builds its own
        // `gpu_mem_bytes` figure from.

        #[test]
        fn last_frame_ui_vertex_bytes_is_zero_before_the_first_render_into_call() {
            let size = 32u32;
            let host = host(size, size);
            let embedded =
                EmbeddedRenderer::new(host.device(), host.format(), EmbeddedColorSpace::Linear);
            assert_eq!(embedded.last_frame_ui_vertex_bytes(), 0);
        }

        #[test]
        fn last_frame_ui_vertex_bytes_counts_a_nonempty_scenes_triangle_lane_vertices() {
            let size = 32u32;
            let host = host(size, size);
            host.clear(wgpu::Color::BLACK);

            let mut scene = Scene::new(crate::Size::new(size as f32, size as f32));
            scene.push(crate::Primitive::Quad(crate::Quad {
                rect: crate::Rect::new(
                    crate::Point::new(0.0, 0.0),
                    crate::Size::new(size as f32, size as f32),
                ),
                fill: crate::Color::rgba(0.0, 1.0, 0.0, 1.0),
                corner_radii: crate::CornerRadii::all(0.0),
                stroke: None,
            }));

            let mut embedded = EmbeddedRenderer::new(
                host.device(),
                host.format(),
                EmbeddedColorSpace::EncodedUnorm,
            );
            let mut encoder =
                host.device()
                    .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                        label: Some("host+mikui embedded vertex-bytes test encoder"),
                    });
            embedded.render_into(
                host.device(),
                host.queue(),
                &mut encoder,
                host.view(),
                (size, size),
                &scene,
                &BitmapTextSystem::new(),
            );
            host.queue().submit(Some(encoder.finish()));

            let bytes = embedded.last_frame_ui_vertex_bytes();
            assert!(bytes > 0, "a drawn quad must allocate triangle-lane bytes");
            assert_eq!(
                bytes % std::mem::size_of::<crate::render::Vertex>(),
                0,
                "the byte count must be a whole number of `Vertex`-sized vertices"
            );
        }

        #[test]
        fn last_frame_ui_vertex_bytes_resets_to_zero_for_an_empty_scene_after_a_nonempty_one() {
            // Committing the frame counters (in
            // `render_into`) runs before the `lane_draws.is_empty()` early
            // return, so a call that draws nothing must still clear the
            // previous call's count, not leave it stale.
            let size = 32u32;
            let host = host(size, size);
            host.clear(wgpu::Color::BLACK);

            let mut nonempty_scene = Scene::new(crate::Size::new(size as f32, size as f32));
            nonempty_scene.push(crate::Primitive::Quad(crate::Quad {
                rect: crate::Rect::new(
                    crate::Point::new(0.0, 0.0),
                    crate::Size::new(size as f32, size as f32),
                ),
                fill: crate::Color::rgba(1.0, 0.0, 0.0, 1.0),
                corner_radii: crate::CornerRadii::all(0.0),
                stroke: None,
            }));

            let mut embedded = EmbeddedRenderer::new(
                host.device(),
                host.format(),
                EmbeddedColorSpace::EncodedUnorm,
            );

            let mut encoder =
                host.device()
                    .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                        label: Some("host+mikui embedded vertex-bytes reset test encoder (1)"),
                    });
            embedded.render_into(
                host.device(),
                host.queue(),
                &mut encoder,
                host.view(),
                (size, size),
                &nonempty_scene,
                &BitmapTextSystem::new(),
            );
            host.queue().submit(Some(encoder.finish()));
            assert!(embedded.last_frame_ui_vertex_bytes() > 0);

            let empty_scene = Scene::new(crate::Size::new(size as f32, size as f32));
            let mut encoder =
                host.device()
                    .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                        label: Some("host+mikui embedded vertex-bytes reset test encoder (2)"),
                    });
            embedded.render_into(
                host.device(),
                host.queue(),
                &mut encoder,
                host.view(),
                (size, size),
                &empty_scene,
                &BitmapTextSystem::new(),
            );
            host.queue().submit(Some(encoder.finish()));

            assert_eq!(
                embedded.last_frame_ui_vertex_bytes(),
                0,
                "an empty-scene call must reset the previous call's byte count to zero"
            );
        }

        // ---- GPU acceptance tests (#234): the Slug glyph + vector-path
        // lanes, dual-gated on `gpu-tests` + `slug` the same way
        // `render::slug_gpu` / `render::dot_vector_gpu` are. Reuses this
        // module's `host` / `pixel_at` / `assert_close` helpers.
        #[cfg(feature = "slug")]
        mod slug_lane {
            use std::sync::Arc;

            use mikui_vector::Vec2;
            use mikui_vector::{
                BandRange, FillRule, GlyphBounds, PlacedSlugGlyph, SlugCurve, SlugGlyph,
            };

            use super::{assert_close, host, pixel_at};
            use crate::render::embedded::{EmbeddedColorSpace, EmbeddedRenderer};
            use crate::scene::Scene;
            use crate::theme::WgpuTheme;
            use crate::types::Point;
            use mikui_text::BitmapTextSystem;

            /// A hand-authored filled square glyph, font units y-up, bounds
            /// (0,0)-(100,100) — same shape as `render::slug_gpu`'s fixture,
            /// duplicated locally since that module is private to its own
            /// file (test-only, not reusable across files).
            fn square_glyph() -> Arc<SlugGlyph> {
                let line = |p0: Vec2, p2: Vec2| SlugCurve { p0, p1: p2, p2 };
                Arc::new(SlugGlyph {
                    revision: 1,
                    fill_rule: FillRule::NonZero,
                    bounds: GlyphBounds {
                        x_min: 0.0,
                        y_min: 0.0,
                        x_max: 100.0,
                        y_max: 100.0,
                    },
                    curves: vec![
                        line(Vec2::new(0.0, 0.0), Vec2::new(100.0, 0.0)),
                        line(Vec2::new(100.0, 0.0), Vec2::new(100.0, 100.0)),
                        line(Vec2::new(100.0, 100.0), Vec2::new(0.0, 100.0)),
                        line(Vec2::new(0.0, 100.0), Vec2::new(0.0, 0.0)),
                    ],
                    horizontal_bands: vec![BandRange {
                        lower: 0.0,
                        upper: 100.0,
                        first_curve: 0,
                        curve_count: 2,
                    }],
                    horizontal_curve_indices: vec![1, 3],
                    vertical_bands: vec![BandRange {
                        lower: 0.0,
                        upper: 100.0,
                        first_curve: 0,
                        curve_count: 2,
                    }],
                    vertical_curve_indices: vec![2, 0],
                })
            }

            #[test]
            fn render_into_drives_the_slug_glyph_lane_with_the_host_color_space() {
                // `OffscreenRenderer::format()` is `Rgba8Unorm`, so this is
                // `EmbeddedColorSpace::EncodedUnorm` — exercising
                // `fs_slug_encode_srgb`, not the pass-through `fs_slug` the
                // standalone `Renderer` always uses. A mid-gray fill (`0.5`)
                // is deliberately not `0.0`/`1.0`: those two are fixed points
                // of the sRGB OETF, so a mistaken pass-through couldn't be
                // told apart from a correct encode at full coverage/alpha.
                //
                // `scene_slug_glyphs` (the scene-level seam `render_into`
                // always goes through) linearizes this *authored*
                // sRGB-perceptual `0.5` to `≈0.214` before it ever reaches
                // the GPU — same as every other Slug/vector-path color in
                // the tree. `fs_slug_encode_srgb` then re-encodes `≈0.214`
                // back to `≈0.5` (the two are exact inverses), so with full
                // coverage and `alpha=1.0` (no background to blend against)
                // the correctly-encoding pipeline's final byte is `≈128` —
                // the *same* byte the authored `0.5` started as. A pipeline
                // that regressed to the pass-through `fs_slug` would instead
                // write the un-encoded linear `0.214` straight through, i.e.
                // `≈55`.
                let size = 64u32;
                let host = host(size, size);
                host.clear(wgpu::Color::BLACK);
                let before = host.read_rgba().expect("baseline readback");

                let mut scene = Scene::new(crate::Size::new(size as f32, size as f32));
                scene.slug_glyph(PlacedSlugGlyph {
                    blob: square_glyph(),
                    // Scale 0.5 px/unit, pen origin bottom-left — lands the
                    // square at screen x,y in [7,57], same placement as
                    // `render::slug_gpu`'s fixture.
                    origin_px: [7.0, 57.0],
                    scale_px_per_unit: 0.5,
                    color: [0.5, 0.5, 0.5, 1.0],
                    cap_height_px: f32::INFINITY,
                    snap_pen_x: false,
                    snap_baseline: false,
                    rotation: 0.0,
                });

                let mut embedded = EmbeddedRenderer::new(
                    host.device(),
                    host.format(),
                    EmbeddedColorSpace::EncodedUnorm,
                );
                let mut encoder =
                    host.device()
                        .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                            label: Some("host+mikui embedded slug lane test encoder"),
                        });
                embedded.render_into(
                    host.device(),
                    host.queue(),
                    &mut encoder,
                    host.view(),
                    (size, size),
                    &scene,
                    &BitmapTextSystem::new(),
                );
                host.queue().submit(Some(encoder.finish()));

                let after = host.read_rgba().expect("post-UI readback");

                // Well inside the square, away from its anti-aliased edges:
                // full coverage, so (per the module doc above) the correctly
                // round-tripped byte is `≈128` — not the un-encoded `≈55` a
                // pass-through `fs_slug` would have written.
                let inside = pixel_at(&after, size, 32, 32);
                assert_close(
                    inside,
                    [128, 128, 128, 255],
                    3,
                    "Slug glyph interior pixel must be sRGB-encoded for an EncodedUnorm host",
                );

                // Untouched: a pixel outside the glyph's bounds must survive
                // `LoadOp::Load` byte-for-byte.
                let outside = pixel_at(&after, size, 2, 2);
                assert_eq!(
                    outside,
                    pixel_at(&before, size, 2, 2),
                    "a pixel outside the Slug glyph must survive untouched"
                );
            }

            /// #267 P1 review follow-up, exercised through the exact call
            /// site the review named — `EmbeddedRenderer::render_into`'s own
            /// `scene_slug_glyphs(&primitives[range], transform_stack.last())`
            /// — not just the CPU seam function called directly, the way
            /// `render::mod`'s own `scene_slug_glyphs`/`vector_path_paints`
            /// regression tests do. A `Primitive::PushTransform` scope with
            /// `scale: 0.0` wrapping a Slug glyph must make it fully
            /// disappear, the literal `set_scale(card, 0.0)` repro applied
            /// to the Slug-text lane rather than a `Card`'s vector chrome.
            #[test]
            fn render_into_collapses_a_zero_scale_transformed_slug_glyph_to_the_background() {
                let size = 64u32;
                let host = host(size, size);
                host.clear(wgpu::Color::BLACK);
                let before = host.read_rgba().expect("baseline readback");

                let mut scene = Scene::new(crate::Size::new(size as f32, size as f32));
                scene.push_transform(crate::scene::NodeTransform {
                    pivot: Point::new(32.0, 32.0),
                    rotation: 0.0,
                    scale: 0.0,
                    opacity: 1.0,
                });
                scene.slug_glyph(PlacedSlugGlyph {
                    blob: square_glyph(),
                    origin_px: [7.0, 57.0],
                    scale_px_per_unit: 0.5,
                    color: [0.5, 0.5, 0.5, 1.0],
                    cap_height_px: f32::INFINITY,
                    snap_pen_x: false,
                    snap_baseline: false,
                    rotation: 0.0,
                });
                scene.pop_transform();

                let mut embedded = EmbeddedRenderer::new(
                    host.device(),
                    host.format(),
                    EmbeddedColorSpace::EncodedUnorm,
                );
                let mut encoder =
                    host.device()
                        .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                            label: Some("host+mikui embedded zero-scale slug test encoder"),
                        });
                embedded.render_into(
                    host.device(),
                    host.queue(),
                    &mut encoder,
                    host.view(),
                    (size, size),
                    &scene,
                    &BitmapTextSystem::new(),
                );
                host.queue().submit(Some(encoder.finish()));

                let after = host.read_rgba().expect("post-UI readback");
                assert_eq!(
                    after, before,
                    "a scale-0 active transform must leave the Slug glyph lane \
                     fully collapsed — the host's own content, untouched"
                );
            }

            // ---- #263: `last_frame_slug_bytes` — the Slug-lane half of the
            // GPU-memory estimate a host (e.g. `examples/host-embed-wgpu`)
            // builds its own `ui_gpu_mem_bytes` figure from, backed by
            // `mikui_wgpu::PreparedSlug::memory_bytes`.

            #[test]
            fn frame_counts_each_referenced_slug_arena_once_across_rollovers() {
                let size = 64;
                let host = host(size, size);
                let mut embedded = EmbeddedRenderer::new(
                    host.device(),
                    host.format(),
                    EmbeddedColorSpace::EncodedUnorm,
                );
                let mut scene = Scene::new(crate::Size::new(size as f32, size as f32));
                let large_glyph = |color| {
                    let mut blob = square_glyph();
                    let outline = Arc::make_mut(&mut blob);
                    outline.curves.resize(8192, outline.curves[0]);
                    PlacedSlugGlyph {
                        blob,
                        origin_px: [7.0, 57.0],
                        scale_px_per_unit: 0.5,
                        color,
                        cap_height_px: f32::INFINITY,
                        snap_pen_x: false,
                        snap_baseline: false,
                        rotation: 0.0,
                    }
                };
                let green = large_glyph([0.0, 1.0, 0.0, 1.0]);
                for glyph in [
                    green.clone(),
                    green,
                    large_glyph([0.0, 0.0, 1.0, 1.0]),
                    large_glyph([1.0, 0.0, 0.0, 1.0]),
                ] {
                    // Separate Slug lane draws, including two using the same arena.
                    scene.push_transform(crate::scene::NodeTransform {
                        pivot: Point::new(0.0, 0.0),
                        rotation: 0.0,
                        scale: 1.0,
                        opacity: 1.0,
                    });
                    scene.slug_glyph(glyph);
                    scene.pop_transform();
                }

                host.clear(wgpu::Color::BLACK);
                let mut encoder = host.device().create_command_encoder(&Default::default());
                embedded.render_into(
                    host.device(),
                    host.queue(),
                    &mut encoder,
                    host.view(),
                    (size, size),
                    &scene,
                    &BitmapTextSystem::new(),
                );
                let arena_bytes = 448 * 1024;
                let geometry_bytes = 8192 * 24 + 2 * 16 + 4 * 4;
                assert_eq!(embedded.slug_geometry_cache_stats().gpu_evictions, 1);
                assert_eq!(
                    embedded.last_frame_slug_geometry_resident_bytes(),
                    2 * arena_bytes
                );
                assert_eq!(
                    embedded.last_frame_slug_geometry_uploaded_bytes(),
                    3 * geometry_bytes
                );
                assert_eq!(
                    embedded.last_frame_slug_bytes(),
                    // Two runs share the first arena and viewport. The new
                    // arena and transient fallback each need their own.
                    3 * 16 + 4 * 112 + geometry_bytes as usize
                );
                host.queue().submit([encoder.finish()]);
                assert_eq!(
                    pixel_at(&host.read_rgba().unwrap(), size, 32, 32),
                    [255, 0, 0, 255]
                );
            }

            #[test]
            fn rotating_scene_paths_reuses_fill_and_stroke_geometry() {
                use mikui_vector::{Bounds, PathCommand, Stroke, VectorPath};

                let size = 64;
                let host = host(size, size);
                let mut embedded = EmbeddedRenderer::new(
                    host.device(),
                    host.format(),
                    EmbeddedColorSpace::EncodedUnorm,
                );
                let mut path = VectorPath::new(
                    vec![
                        PathCommand::MoveTo(Vec2::new(0.0, 4.0)),
                        PathCommand::LineTo(Vec2::new(16.0, 4.0)),
                        PathCommand::LineTo(Vec2::new(16.0, 12.0)),
                        PathCommand::LineTo(Vec2::new(0.0, 12.0)),
                        PathCommand::Close,
                    ],
                    FillRule::NonZero,
                    Bounds::new(Vec2::ZERO, Vec2::ZERO),
                );
                path.transform.tx = 4.0;
                let path = crate::PlacedVectorPath {
                    path: Arc::new(path),
                    origin_px: [32.0, 32.0],
                    scale_px_per_unit: 1.0,
                    fill_color: Some(crate::Color::rgb(0.0, 1.0, 0.0)),
                    stroke: Some(Stroke::new(2.0)),
                    stroke_color: crate::Color::rgb(0.0, 0.0, 1.0),
                };
                let mut render = |rotations: &[f32]| {
                    host.clear(wgpu::Color::BLACK);
                    let mut scene = Scene::new(crate::Size::new(size as f32, size as f32));
                    for &rotation in rotations {
                        scene.push_transform(crate::scene::NodeTransform {
                            pivot: Point::new(32.0, 32.0),
                            rotation,
                            scale: 1.0,
                            opacity: 1.0,
                        });
                        scene.vector_path(path.clone());
                        scene.pop_transform();
                    }
                    let mut encoder = host.device().create_command_encoder(&Default::default());
                    embedded.render_into(
                        host.device(),
                        host.queue(),
                        &mut encoder,
                        host.view(),
                        (size, size),
                        &scene,
                        &BitmapTextSystem::new(),
                    );
                    host.queue().submit([encoder.finish()]);
                    (
                        host.read_rgba().unwrap(),
                        embedded.last_frame_slug_geometry_uploaded_bytes(),
                        embedded.slug_geometry_cache_stats(),
                    )
                };
                let (cold, upload, stats) = render(&[0.0, std::f32::consts::FRAC_PI_2]);
                assert!(upload > 0);
                assert_eq!((stats.cpu_path_entries, stats.gpu_entries), (2, 2));
                assert_eq!(pixel_at(&cold, size, 42, 24), [0, 255, 0, 255]);
                assert_eq!(pixel_at(&cold, size, 40, 42), [0, 255, 0, 255]);
                assert_eq!(pixel_at(&cold, size, 44, 42), [0, 0, 255, 255]);

                let (warm, upload, warm_stats) = render(&[-std::f32::consts::FRAC_PI_2]);
                assert_eq!(upload, 0);
                assert_eq!(warm_stats, stats);
                assert_eq!(pixel_at(&warm, size, 24, 22), [0, 255, 0, 255]);
                assert_eq!(pixel_at(&warm, size, 19, 22), [0, 0, 255, 255]);
                assert_eq!(pixel_at(&warm, size, 40, 42), [0, 0, 0, 255]);
            }

            #[test]
            fn last_frame_slug_bytes_counts_a_drawn_glyphs_gpu_buffers() {
                let size = 64u32;
                let host = host(size, size);
                host.clear(wgpu::Color::BLACK);

                let mut scene = Scene::new(crate::Size::new(size as f32, size as f32));
                scene.slug_glyph(PlacedSlugGlyph {
                    blob: square_glyph(),
                    origin_px: [7.0, 57.0],
                    scale_px_per_unit: 0.5,
                    color: [0.5, 0.5, 0.5, 1.0],
                    cap_height_px: f32::INFINITY,
                    snap_pen_x: false,
                    snap_baseline: false,
                    rotation: 0.0,
                });

                let mut embedded = EmbeddedRenderer::new(
                    host.device(),
                    host.format(),
                    EmbeddedColorSpace::EncodedUnorm,
                );
                assert_eq!(
                    embedded.last_frame_slug_bytes(),
                    0,
                    "zero before the first render_into call"
                );
                let mut encoder =
                    host.device()
                        .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                            label: Some("host+mikui embedded slug-bytes test encoder"),
                        });
                embedded.render_into(
                    host.device(),
                    host.queue(),
                    &mut encoder,
                    host.view(),
                    (size, size),
                    &scene,
                    &BitmapTextSystem::new(),
                );
                host.queue().submit(Some(encoder.finish()));

                assert!(embedded.last_frame_slug_bytes() > 0);
                assert_eq!(
                    embedded.last_frame_slug_geometry_uploaded_bytes(),
                    4 * 24 + 2 * 16 + 4 * 4
                );
                let cold = host.read_rgba().unwrap();
                let resident = embedded.slug_geometry_cache_stats();
                host.clear(wgpu::Color::BLACK);
                let mut encoder = host.device().create_command_encoder(&Default::default());
                embedded.render_into(
                    host.device(),
                    host.queue(),
                    &mut encoder,
                    host.view(),
                    (size, size),
                    &scene,
                    &BitmapTextSystem::new(),
                );
                host.queue().submit([encoder.finish()]);
                assert_eq!(embedded.last_frame_slug_geometry_uploaded_bytes(), 0);
                assert_eq!(embedded.slug_geometry_cache_stats(), resident);
                assert_eq!(host.read_rgba().unwrap(), cold);
            }

            #[test]
            fn last_frame_slug_bytes_resets_to_zero_for_an_empty_scene_after_a_nonempty_one() {
                let size = 64u32;
                let host = host(size, size);
                host.clear(wgpu::Color::BLACK);

                let mut nonempty_scene = Scene::new(crate::Size::new(size as f32, size as f32));
                nonempty_scene.slug_glyph(PlacedSlugGlyph {
                    blob: square_glyph(),
                    origin_px: [7.0, 57.0],
                    scale_px_per_unit: 0.5,
                    color: [0.5, 0.5, 0.5, 1.0],
                    cap_height_px: f32::INFINITY,
                    snap_pen_x: false,
                    snap_baseline: false,
                    rotation: 0.0,
                });

                let mut embedded = EmbeddedRenderer::new(
                    host.device(),
                    host.format(),
                    EmbeddedColorSpace::EncodedUnorm,
                );

                let mut encoder =
                    host.device()
                        .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                            label: Some("host+mikui embedded slug-bytes reset test encoder (1)"),
                        });
                embedded.render_into(
                    host.device(),
                    host.queue(),
                    &mut encoder,
                    host.view(),
                    (size, size),
                    &nonempty_scene,
                    &BitmapTextSystem::new(),
                );
                host.queue().submit(Some(encoder.finish()));
                assert!(embedded.last_frame_slug_bytes() > 0);

                let empty_scene = Scene::new(crate::Size::new(size as f32, size as f32));
                let mut encoder =
                    host.device()
                        .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                            label: Some("host+mikui embedded slug-bytes reset test encoder (2)"),
                        });
                embedded.render_into(
                    host.device(),
                    host.queue(),
                    &mut encoder,
                    host.view(),
                    (size, size),
                    &empty_scene,
                    &BitmapTextSystem::new(),
                );
                host.queue().submit(Some(encoder.finish()));

                assert_eq!(
                    embedded.last_frame_slug_bytes(),
                    0,
                    "an empty-scene call must reset the previous call's Slug byte count to zero"
                );
            }

            #[test]
            fn render_into_drives_the_vector_path_lane() {
                // The walker, compiled with `slug`, draws a status `Icon` as a
                // `Primitive::VectorPath` circle — the same scene-level seam
                // `render::dot_vector_gpu` exercises against the standalone
                // path, driven here through `EmbeddedRenderer::render_into`
                // instead.
                let size = 32u32;
                let host = host(size, size);
                host.clear(wgpu::Color::BLACK);
                let before = host.read_rgba().expect("baseline readback");

                let theme = WgpuTheme::default();
                let scene = crate::walker::status_circle_scene(size, 8);

                let mut embedded = EmbeddedRenderer::new(
                    host.device(),
                    host.format(),
                    EmbeddedColorSpace::EncodedUnorm,
                );
                let mut encoder =
                    host.device()
                        .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                            label: Some("host+mikui embedded vector path test encoder"),
                        });
                embedded.render_into(
                    host.device(),
                    host.queue(),
                    &mut encoder,
                    host.view(),
                    (size, size),
                    &scene,
                    &BitmapTextSystem::new(),
                );
                host.queue().submit(Some(encoder.finish()));

                let after = host.read_rgba().expect("post-UI readback");

                // `fill_color.to_linear_rgba()` (the scene-level seam) and
                // `fs_slug_encode_srgb`'s OETF are exact inverses, so with
                // full coverage the shader's output color round-trips back
                // to the theme's authored sRGB fill — but the theme's
                // `success` token is *not* fully opaque (`a = 0.96`), so
                // that round-tripped color still blends against the black
                // clear per `wgpu::BlendState::ALPHA_BLENDING`
                // (`src * src_a + dst * (1 - src_a)`, `dst = 0` here): the
                // expected byte is `fill.{r,g,b} * fill.a * 255`, not the
                // fill color alone. A pipeline that regressed to the
                // pass-through `fs_slug` would instead blend the
                // *un-encoded* linear fill (visibly darker).
                let fill = theme.tokens.success;
                let expected = [
                    (fill.r * fill.a * 255.0).round() as u8,
                    (fill.g * fill.a * 255.0).round() as u8,
                    (fill.b * fill.a * 255.0).round() as u8,
                    255,
                ];
                let covered = pixel_at(&after, size, 16, 16);
                assert_close(
                    covered,
                    expected,
                    3,
                    "the dot's own centre must round-trip to the authored sRGB fill color blended over black",
                );

                // Untouched: a corner well outside the dot's radius must
                // survive `LoadOp::Load` byte-for-byte.
                let outside = pixel_at(&after, size, 1, 1);
                assert_eq!(
                    outside,
                    pixel_at(&before, size, 1, 1),
                    "a pixel outside the vector path must survive untouched"
                );
            }

            // ---- #259: component `Primitive::Text` routed through
            // `set_slug_font` + `expand_slug_text`, mirroring the standalone
            // `Renderer`'s own #171 Part B.2 wiring.

            const ABEL: &[u8] =
                include_bytes!("../../../text/tests/fixtures/abel/Abel-Regular.ttf");

            /// Register the licensed Abel fixture as a Slug provider beside
            /// the built-in bitmap face.
            fn registered() -> (mikui_text::CompositeTextSystem, mikui_text::FontId) {
                let mut sys = mikui_text::CompositeTextSystem::new();
                let id = sys
                    .register_sfnt_face(Arc::from(ABEL.to_vec().into_boxed_slice()), 0)
                    .expect("Abel registers");
                (sys, id)
            }

            /// One `Primitive::Text` scene, identical across both tests below
            /// — only `EmbeddedRenderer::set_slug_font` differs between runs.
            fn text_scene(size: u32) -> Scene {
                use crate::scene::Text;
                use crate::types::{FontFaceId, FontWeight, TextAlign, TextStyle};

                let mut scene = Scene::new(crate::Size::new(size as f32, size as f32));
                scene.text(Text {
                    rect: crate::Rect::new(Point::new(4.0, 32.0), crate::Size::new(88.0, 32.0)),
                    content: "Mag".to_string(),
                    style: TextStyle {
                        base_direction: Default::default(),
                        font: FontFaceId(mikui_text::FontId::BITMAP.raw()),
                        font_size_px: 24.0,
                        line_height_px: 28.0,
                        color: crate::Color::rgb(1.0, 1.0, 1.0),
                        align: TextAlign::Start,
                        weight: FontWeight::Regular,
                    },
                });
                scene
            }

            /// Render `scene` into a fresh offscreen host through `text_system`,
            /// building the `EmbeddedRenderer` against that *same* host's
            /// device/format (a pipeline built against one `OffscreenRenderer`'s
            /// device cannot draw into another's), optionally selecting
            /// `slug_font_id`. Returns the readback RGBA bytes.
            fn render_text(
                text_system: &dyn mikui_text::TextSystem,
                slug_font_id: Option<mikui_text::FontId>,
                size: u32,
                scene: &Scene,
            ) -> Vec<u8> {
                let host = host(size, size);
                host.clear(wgpu::Color::BLACK);
                let mut embedded = EmbeddedRenderer::new(
                    host.device(),
                    host.format(),
                    EmbeddedColorSpace::EncodedUnorm,
                );
                embedded.set_slug_font(slug_font_id);
                let mut encoder =
                    host.device()
                        .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                            label: Some("host+mikui embedded component-text test encoder"),
                        });
                embedded.render_into(
                    host.device(),
                    host.queue(),
                    &mut encoder,
                    host.view(),
                    (size, size),
                    scene,
                    text_system,
                );
                host.queue().submit(Some(encoder.finish()));
                host.read_rgba().expect("component-text readback")
            }

            #[test]
            fn render_into_keeps_component_text_on_the_bitmap_lane_by_default() {
                // A `CompositeTextSystem` with a Slug face registered, but no
                // `set_slug_font` call, must render component text exactly
                // like the plain `BitmapTextSystem` every other test in this
                // file uses — the "default OFF" half of #171 Part B.2's
                // contract, now proven for the embedded path too.
                let size = 96u32;
                let (sys, _abel_id) = registered();
                let scene = text_scene(size);

                let composite_bytes = render_text(&sys, None, size, &scene);
                let bitmap_bytes = render_text(&BitmapTextSystem::new(), None, size, &scene);

                assert_eq!(
                    composite_bytes, bitmap_bytes,
                    "an embedded renderer with no `set_slug_font` call must stay byte-identical \
                     to the bitmap-only path, even when the text system has a Slug face registered"
                );
            }

            #[test]
            fn render_into_routes_component_text_through_the_slug_lane_once_a_font_is_selected() {
                // The regression #259 exists to fix: before `EmbeddedRenderer`
                // learned `set_slug_font`/`expand_slug_text`, swapping in a
                // `CompositeTextSystem` with a registered real face compiled
                // and ran, but the registered face was never looked up —
                // `tessellate_text` always asks for `FontId::BITMAP`. This
                // proves selecting a Slug font actually changes the rendered
                // output.
                let size = 96u32;
                let (sys, abel_id) = registered();
                let scene = text_scene(size);

                let bitmap_bytes = render_text(&sys, None, size, &scene);
                let slug_bytes = render_text(&sys, Some(abel_id), size, &scene);

                assert_ne!(
                    bitmap_bytes, slug_bytes,
                    "selecting a Slug font via `set_slug_font` must change the rendered \
                     component text (bitmap lane vs. real anti-aliased Slug glyphs) — an \
                     unchanged readback means `render_into` never reached `expand_slug_text`"
                );
            }
        }

        /// #533's own scope note: "verify against the real shader output
        /// (not a derived formula) for both the browser/wasm and native
        /// paths separately." This covers the browser/wasm half — the
        /// `EncodedUnorm` combined-`Quad` border-over-fill path
        /// `disabled_stroke_color`'s `StrokeDrawShape::Combined` case
        /// (`disabled_dim_border`/`visible_border`) exists to fix — by
        /// comparing two REAL renders through the real `quad_color`
        /// shader rather than re-deriving an expected byte value by hand
        /// (that derivation already lives in `components::button`'s own
        /// CPU unit tests; this is the thing those tests *can't* prove:
        /// that painting the formula's output through the real pipeline
        /// actually looks like 50% backdrop/enabled, byte for byte). This
        /// test builds its own `Primitive::Quad` directly (not through
        /// `components::button`), the same combined fill+stroke shape
        /// every build draws here regardless of the crate's `slug`
        /// feature — `EmbeddedRenderer` has no separate-`VectorPath`
        /// chrome path at all (see this module's own "What it does not
        /// (yet) support" doc) — so it is not itself feature-gated;
        /// `disabled_stroke_color` is always called with
        /// `StrokeDrawShape::Combined` below, matching that geometry.
        #[test]
        fn disabled_border_carrying_button_matches_fifty_percent_of_its_real_enabled_render() {
            use crate::components::{
                composite_over, disabled_dim, disabled_stroke_color, StrokeDrawShape,
            };
            use crate::theme::{ButtonSize, ButtonVariant, WgpuTheme};
            use crate::{BlendSpace, Stroke};

            let size = 64u32;
            let backdrop_wgpu = wgpu::Color {
                r: 0.85,
                g: 0.85,
                b: 0.85,
                a: 1.0,
            };
            let backdrop_color = crate::Color::rgba(0.85, 0.85, 0.85, 1.0);

            let theme = WgpuTheme::default();
            // `Outline` is the one variant that still carries a real,
            // visible border today (#529 removed `Secondary`'s) — see
            // `WgpuTheme::button_style_for_blend_space`'s own `Outline`
            // arm.
            let style = theme.button_style_for_blend_space(
                ButtonVariant::Outline,
                ButtonSize::Default,
                BlendSpace::SrgbDirect,
                backdrop_color,
            );
            assert!(
                style.idle_stroke.a > 0.0,
                "precondition: Outline must have a real, visible border for \
                 this test to mean anything"
            );

            // An exaggerated stroke width — the theme's own real hairline
            // (1px) is too thin to sample a non-anti-aliased interior
            // pixel reliably; only the *colors* are under test here, not
            // real component geometry (same convention `linear_blend_gpu`'s
            // full-viewport quad already uses).
            let stroke_width = 16.0f32;
            let rect = crate::Rect::new(
                crate::Point::new(8.0, 8.0),
                crate::Size::new(size as f32 - 16.0, size as f32 - 16.0),
            );
            // Well inside the ring: 8px in from the rect's own edge, on a
            // stroke that's 16px wide — nowhere near either the outer
            // (backdrop) or inner (fill) anti-aliased transition.
            let sample_x = rect.origin.x as u32 + 8;
            let sample_y = size / 2;

            let render = |fill: crate::Color, stroke: crate::Color| -> [u8; 4] {
                let host = host(size, size);
                host.clear(backdrop_wgpu);
                let mut embedded = EmbeddedRenderer::new(
                    host.device(),
                    host.format(),
                    EmbeddedColorSpace::EncodedUnorm,
                );
                let mut scene = Scene::new(crate::Size::new(size as f32, size as f32));
                scene.push(crate::Primitive::Quad(crate::Quad {
                    rect,
                    fill,
                    corner_radii: crate::CornerRadii::all(style.corner_radius),
                    stroke: Some(Stroke {
                        color: stroke,
                        width: stroke_width,
                    }),
                }));
                let mut encoder =
                    host.device()
                        .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                            label: Some("disabled-border #533 test encoder"),
                        });
                embedded.render_into(
                    host.device(),
                    host.queue(),
                    &mut encoder,
                    host.view(),
                    (size, size),
                    &scene,
                    &BitmapTextSystem::new(),
                );
                host.queue().submit(Some(encoder.finish()));
                let rgba = host.read_rgba().expect("readback");
                pixel_at(&rgba, size, sample_x, sample_y)
            };

            let enabled_border = render(style.idle_fill, style.idle_stroke);

            let visible_fill =
                composite_over(style.idle_fill, backdrop_color, BlendSpace::SrgbDirect);
            let disabled_fill = disabled_dim(
                style.idle_fill,
                backdrop_color,
                backdrop_color,
                BlendSpace::SrgbDirect,
            );
            let disabled_stroke = disabled_stroke_color(
                style.idle_stroke,
                style.idle_fill,
                visible_fill,
                backdrop_color,
                BlendSpace::SrgbDirect,
                StrokeDrawShape::Combined,
            );
            let disabled_border = render(disabled_fill, disabled_stroke);

            let backdrop_px = pixel_at(
                &{
                    let host = host(size, size);
                    host.clear(backdrop_wgpu);
                    host.read_rgba().expect("backdrop-only readback")
                },
                size,
                sample_x,
                sample_y,
            );

            for channel in 0..3 {
                let expected =
                    ((backdrop_px[channel] as u16 + enabled_border[channel] as u16) / 2) as u8;
                let diff = disabled_border[channel].abs_diff(expected);
                assert!(
                    diff <= 4,
                    "channel {channel}: disabled border was {}, expected ~{expected} \
                     (50% of real backdrop {} and real enabled border {}) — \
                     disabled_stroke_color's real output must land where the real \
                     shader's own 50% group-opacity composite would, not just where \
                     a hand-derived formula predicts",
                    disabled_border[channel],
                    backdrop_px[channel],
                    enabled_border[channel]
                );
            }
        }

        /// #533 review round 2 (Finding 1): the test above deliberately
        /// samples deep inside a 16px-wide stroke ring, 8px from either
        /// anti-aliased edge — nowhere near `quad_color`'s own fill/stroke
        /// inner transition (`aa_mode == 2.0`'s fractional `t`). That
        /// transition is exactly where `disabled_dim_border`'s old
        /// approach (bake two *separately* dimmed fill/stroke endpoints,
        /// let the shader's own AA mix interpolate between them) and the
        /// real, correct group-opacity semantics (mix the real enabled
        /// colors first, dim the one mixed result once) diverge — dimming
        /// is not distributive over that interpolation. This test samples
        /// a 1.5px stroke on a whole-pixel rect, whose inner edge falls in
        /// the middle of a texel, and reproduces `walker::render_button`'s
        /// own `use_shader_group_opacity` primitive sequence exactly
        /// (`PushTransform{opacity: DISABLED_CSS_ALPHA_FACTOR}` around the
        /// real, undimmed `Quad`, then `PopTransform`) rather than
        /// re-deriving a CPU formula — so a regression back to the old
        /// per-endpoint-dimming approach fails this test even though it
        /// still passes the fifty-percent test above.
        #[test]
        fn disabled_border_fractional_aa_edge_matches_real_group_opacity() {
            use crate::components::DISABLED_CSS_ALPHA_FACTOR;
            use crate::scene::NodeTransform;
            use crate::{Color, Stroke};

            let size = 32u32;
            // Both fill and backdrop are the same opaque white — the outer
            // (backdrop/stroke) edge is then invisible (no color change
            // crosses it), isolating the inner fill/stroke transition as
            // the *only* visible AA boundary this test samples. The
            // stroke is opaque black — the review's own illustrative repro
            // ("a black stroke over a white fill and backdrop"). The bug
            // is not about alpha compositing at all: `quad_color`'s own
            // fill/stroke AA mix runs in *linear* light (every `Color` is
            // linearized on upload, `gui_vertices`' own `to_linear_rgba`
            // call), but `disabled_dim`'s group-opacity lerp is "always
            // direct sRGB" (gamma-encoded, non-linear) — baking the dim
            // into each endpoint *before* that linear mix means the mix
            // runs on `linearize(dim_srgb(color))`, not
            // `dim_srgb(srgb_encode(mix_linear(real_colors)))`; those two
            // don't commute (gamma decode is non-linear), independent of
            // either endpoint's own alpha. Full opacity on both endpoints
            // isolates exactly this gamma-space-ordering error — measured
            // at exactly the review's own numbers, 204 (old) vs 221
            // (correct), at this test's own 50%-coverage sample point.
            let backdrop_wgpu = wgpu::Color {
                r: 1.0,
                g: 1.0,
                b: 1.0,
                a: 1.0,
            };
            let fill = Color::rgba(1.0, 1.0, 1.0, 1.0);
            let stroke = Color::rgba(0.0, 0.0, 0.0, 1.0);

            // A stroked quad is put on whole pixels, so a half-pixel of
            // stroke width is what leaves the inner AA transition inside a
            // texel.
            let stroke_width = 1.5f32;
            let rect = crate::Rect::new(
                crate::Point::new(10.0, 10.0),
                crate::Size::new(size as f32 - 20.0, size as f32 - 20.0),
            );
            let sample_y = size / 2;
            // `quad_color`'s own inner transition (`t == 0.5`,
            // `ui_triangles.wgsl`: `t = clamp(0.5 + (d + stroke_width)/px,
            // 0, 1)`) sits exactly where the outer-edge SDF `d ==
            // -stroke_width` — `stroke_width` px further in from the
            // rect's own left edge than the outer (backdrop/stroke)
            // boundary at `rect.origin.x`. The texel whose own *center*
            // (`x + 0.5`) lands closest to that point is `sample_x` below.
            // Deliberately not picked by scanning for "the byte value
            // farthest from either pure endpoint": in sRGB-encoded byte
            // space that's a *different* texel, skewed well past the
            // stroke's own true `t == 0.5` center-line by the gamma
            // curve's own non-linearity (the dumped values below once
            // confirmed this: `x = inner_edge - 1` reads back as the
            // *full*-coverage ground truth already, where old and new
            // have already reconverged — not informative for this test).
            let sample_x = (rect.origin.x + stroke_width - 0.5).round() as u32;

            let render_full = |quad: crate::Quad, opacity: Option<f32>| -> Vec<u8> {
                let host = host(size, size);
                host.clear(backdrop_wgpu);
                let mut embedded = EmbeddedRenderer::new(
                    host.device(),
                    host.format(),
                    EmbeddedColorSpace::EncodedUnorm,
                );
                let mut scene = Scene::new(crate::Size::new(size as f32, size as f32));
                if let Some(opacity) = opacity {
                    scene.push_transform(NodeTransform {
                        pivot: quad.rect.origin,
                        rotation: 0.0,
                        scale: 1.0,
                        opacity,
                    });
                }
                scene.push(crate::Primitive::Quad(quad));
                if opacity.is_some() {
                    scene.pop_transform();
                }
                let mut encoder =
                    host.device()
                        .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                            label: Some("disabled-border fractional-AA #533 test encoder"),
                        });
                embedded.render_into(
                    host.device(),
                    host.queue(),
                    &mut encoder,
                    host.view(),
                    (size, size),
                    &scene,
                    &BitmapTextSystem::new(),
                );
                host.queue().submit(Some(encoder.finish()));
                host.read_rgba().expect("readback")
            };

            let quad = crate::Quad {
                rect,
                fill,
                corner_radii: crate::CornerRadii::all(0.0),
                stroke: Some(Stroke {
                    color: stroke,
                    width: stroke_width,
                }),
            };
            let pure_stroke_quad = crate::Quad {
                rect,
                fill: Color::rgba(stroke.r, stroke.g, stroke.b, 1.0),
                corner_radii: crate::CornerRadii::all(0.0),
                stroke: None,
            };

            let enabled_rgba = render_full(quad, None);
            let pure_stroke_rgba = render_full(pure_stroke_quad, None);
            let backdrop_rgba = {
                let host = host(size, size);
                host.clear(backdrop_wgpu);
                host.read_rgba().expect("backdrop-only readback")
            };

            let enabled_px = pixel_at(&enabled_rgba, size, sample_x, sample_y);
            let pure_stroke_px = pixel_at(&pure_stroke_rgba, size, sample_x, sample_y);
            let backdrop_px = pixel_at(&backdrop_rgba, size, sample_x, sample_y);
            assert_ne!(
                enabled_px, pure_stroke_px,
                "sanity: the sampled pixel must be a genuine fractional AA \
                 mix at the fill/stroke inner transition, not simply a \
                 solid stroke-colored readback, or this test would not be \
                 exercising the case `disabled_dim_border`'s old \
                 per-endpoint dimming gets wrong — enabled={enabled_px:?} \
                 pure_stroke={pure_stroke_px:?}"
            );
            assert_ne!(
                enabled_px, backdrop_px,
                "sanity: the sampled pixel must be inside the stroke's own \
                 AA transition, not out past the (invisible, same-color) \
                 outer edge — enabled={enabled_px:?} backdrop={backdrop_px:?}"
            );

            let disabled_rgba = render_full(quad, Some(DISABLED_CSS_ALPHA_FACTOR));
            let disabled_px = pixel_at(&disabled_rgba, size, sample_x, sample_y);

            for channel in 0..3 {
                let expected =
                    ((backdrop_px[channel] as u16 + enabled_px[channel] as u16) / 2) as u8;
                let diff = disabled_px[channel].abs_diff(expected);
                assert!(
                    diff <= 3,
                    "channel {channel}: disabled border at the fractional AA \
                     edge (sampled x={sample_x}) was {}, expected ~{expected} \
                     (a direct-sRGB 50% lerp of the real backdrop {} and the \
                     real enabled render {}) — see #533 review round 2's \
                     Finding 1: dimming the fill/stroke endpoints separately \
                     before `quad_color`'s own AA mix does not equal mixing \
                     the real enabled colors first and dimming the result \
                     once",
                    disabled_px[channel],
                    backdrop_px[channel],
                    enabled_px[channel]
                );
            }
        }

        #[test]
        fn disabled_outline_label_and_border_blend_over_the_same_live_backdrop() {
            use crate::walker::{walk_app_tree, WalkOptions};
            use crate::{
                BlendSpace, Color, CornerRadii, Point, Primitive, Quad, Rect, Size,
                WgpuRendererRegistry, WgpuTheme,
            };
            use mikui_core::components::{Button, Mikui as CoreMikui};
            use mikui_runtime::ButtonVariant;

            // At 3x, a bitmap cell's 0.2 logical-pixel halo reaches adjacent
            // physical pixel centers. At 1x it overlaps only the solid cell.
            let viewport = Size::new(128.0, 128.0);
            let size = 384;
            let host = host(size, size);
            let mut embedded = EmbeddedRenderer::new(
                host.device(),
                host.format(),
                EmbeddedColorSpace::EncodedUnorm,
            );
            let text_system = BitmapTextSystem::new();
            let registry = WgpuRendererRegistry::with_defaults();
            let mut read = |scene: &Scene| {
                host.clear(wgpu::Color::TRANSPARENT);
                let mut encoder = host.device().create_command_encoder(&Default::default());
                embedded.render_into(
                    host.device(),
                    host.queue(),
                    &mut encoder,
                    host.view(),
                    (size, size),
                    scene,
                    &text_system,
                );
                host.queue().submit(Some(encoder.finish()));
                host.read_rgba().expect("readback")
            };

            for (name, theme) in [("light", WgpuTheme::light()), ("dark", WgpuTheme::dark())] {
                let options = WalkOptions {
                    viewport,
                    theme,
                    text_system: &text_system,
                    slug_font_id: None,
                    slug_font_id_bold: None,
                    slug_font_id_medium: None,
                    caret_visible: true,
                    focus_ring_fade_delta: 1.0,
                    scroll_offsets: &Default::default(),
                    hovered_node: None,
                    armed_node: None,
                    focused_node: None,
                    root_backdrop: None,
                    blend_space: BlendSpace::SrgbDirect,
                };
                let button_scene = |disabled| {
                    let app = CoreMikui::new().child(
                        Button::new("Save")
                            .variant(ButtonVariant::Outline)
                            .on_press(|| {})
                            .disabled(disabled),
                    );
                    walk_app_tree(app.tree(), &registry, &options)
                        .expect("walk")
                        .scene
                };
                let enabled = button_scene(false);
                let disabled = button_scene(true);
                let [Primitive::Quad(quad), Primitive::Text(_)] = enabled.primitives.as_slice()
                else {
                    panic!("expected enabled Outline chrome and label");
                };
                if name == "light" {
                    assert_eq!(quad.fill.a, 0.0);
                } else {
                    assert!((0.0..1.0).contains(&quad.fill.a) && quad.fill.a > 0.0);
                }

                // Isolate the enabled label on a transparent target so alpha
                // identifies solid glyph and halo-only pixels independently of
                // their contrast against the button fill and backdrop.
                let mut label_only = enabled.clone();
                label_only.primitives.remove(0);
                let coverage = read(&label_only);

                for level in [48u8, 224] {
                    let gray = f32::from(level) / 255.0;
                    let mut backdrop = Scene::new(viewport);
                    backdrop.quad(Quad {
                        rect: Rect::new(Point::new(0.0, 0.0), viewport),
                        fill: Color::rgba(gray, gray, gray, 1.0),
                        corner_radii: CornerRadii::all(0.0),
                        stroke: None,
                    });
                    let background = read(&backdrop);
                    let mut chrome = backdrop.clone();
                    chrome.quad(*quad);
                    let chrome = read(&chrome);
                    let mut enabled_live = backdrop.clone();
                    enabled_live
                        .primitives
                        .extend_from_slice(&enabled.primitives);
                    let enabled_live = read(&enabled_live);
                    backdrop.primitives.extend_from_slice(&disabled.primitives);
                    let disabled_live = read(&backdrop);

                    let mut solid = 0;
                    let mut halo = 0;
                    let mut chrome_pixels = 0;
                    for (i, (((bg, on), off), chrome)) in background
                        .chunks_exact(4)
                        .zip(enabled_live.chunks_exact(4))
                        .zip(disabled_live.chunks_exact(4))
                        .zip(chrome.chunks_exact(4))
                        .enumerate()
                    {
                        let sample = match coverage[i * 4 + 3] {
                            255 if on != chrome => {
                                solid += 1;
                                "solid glyph"
                            }
                            1..=254 if on != chrome => {
                                halo += 1;
                                "halo only"
                            }
                            0 if on != bg => {
                                chrome_pixels += 1;
                                "chrome"
                            }
                            _ => "background",
                        };
                        for channel in 0..4 {
                            let sum = u16::from(bg[channel]) + u16::from(on[channel]);
                            let doubled = 2 * u16::from(off[channel]);
                            // Scratch and live blends each round to UNORM bytes.
                            // Allow one output byte for fractional coverage.
                            let tolerance = if sample == "solid glyph" && sum % 2 == 0 {
                                0
                            } else {
                                2
                            };
                            assert!(
                                doubled.abs_diff(sum) <= tolerance,
                                "{name} Outline on {level}, {sample} at ({}, {}), channel {channel}: disabled {}, expected {sum}/2 from backdrop {} and enabled {}",
                                i % size as usize,
                                i / size as usize,
                                off[channel],
                                bg[channel],
                                on[channel],
                            );
                        }
                    }
                    assert!(
                        solid > 0 && halo > 0 && chrome_pixels > 0,
                        "{name} Outline on {level}: {solid} solid glyph, {halo} halo, {chrome_pixels} chrome pixels"
                    );
                }
            }
        }
    }
}
