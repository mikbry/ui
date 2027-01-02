//! WGPU triangle renderer for mikui UI primitives.
//! Owns surface configuration, render pipelines, vertex upload, and frame
//! submission for tessellated UI triangles.
//!
//! # Kept vs dropped — port of the upstream reference
//!
//! The reference renderer this port draws from (an unrelated 3D scene
//! viewer) is a 2 854-line, multi-pass pipeline. mikui only needs the load-
//! bearing 2D UI slice; the rest is 3D-scene concerns that have no place
//! in a UI renderer.
//!
//! **Kept**
//!
//! - `Renderer::new` adapter / device / queue / surface negotiation. mikui
//!   picks the first sRGB surface format, falls back to the default, and
//!   defaults to `Fifo` present mode — same shape as the reference.
//! - MSAA capability probe (`pick_sample_count`). Both the swapchain color
//!   format **and** the depth format have to advertise the requested
//!   sample count, otherwise pipeline creation fails at runtime. mikui ships
//!   without depth (the UI pass writes directly to the swapchain), so the
//!   probe only needs the color flags — see `pick_sample_count`.
//! - UI vertex / fragment entry points. Pixel-space scene coordinates →
//!   NDC happens on the CPU in `gui_vertices`; the vertex shader passes
//!   the result through and the fragment shader writes the per-vertex
//!   color. This is the entire load-bearing GPU contract for a 2D UI.
//! - `Renderer::resize` with a zero-size guard. wgpu refuses to configure
//!   a `0×N` or `N×0` surface, so the guard is mandatory, not defensive.
//! - `RenderOutcome` enum (`Drawn` / `Skipped` / `NeedsReconfigure`) so
//!   the caller can decide whether to drive another frame or reconfigure
//!   the surface.
//!
//! **Dropped** (each with one-line rationale)
//!
//! - **3D scene pass** (`vs_scene` / `fs_scene`, lighting uniforms,
//!   per-material shading, vertex AO, tone mapping). mikui has no 3D
//!   scene — every primitive the tessellator emits is a flat colored
//!   triangle.
//! - **Shadow map pass** (`vs_shadow`, depth-only pipeline, PCF sampler,
//!   `ShadowUniform`). No light, no shadows.
//! - **Screen-space ambient occlusion** (`AmbientOcclusionPass`, geometry
//!   prepass writing view-space normals, R8 AO target, scene bind-group
//!   AO slot). UI elements are 2D — no depth or normal to derive occlusion
//!   from.
//! - **Selection outline pass** (`SelectionOutlinePass`, jump-flood ping-
//!   pong on Rg16Float). UI selection is communicated by recoloring the
//!   primitive in the scene, not by a post-process outline.
//! - **Progressive accumulator** (`accumulator.wgsl`, Rgba16Float ping-
//!   pong, running-average weight, `frames_since_input` counter). The UI
//!   has no Monte-Carlo noise to converge — every frame is deterministic
//!   from the scene description.
//! - **Camera / lighting / shadow uniforms.** Replaced by the
//!   identity-NDC mapping in `gui_vertices`. The UI pipeline takes
//!   no bind groups at all.
//! - **Depth attachment.** The UI draws back-to-front in primitive order
//!   and uses alpha blending; depth would only force us to keep a
//!   matching multisampled depth view on resize for no visual gain.

#[cfg(not(target_arch = "wasm32"))]
use std::ops::Range;
#[cfg(all(winit_shell, not(target_arch = "wasm32")))]
use std::sync::Arc;

use bytemuck::{Pod, Zeroable};
// #511: unconditional, not `#[cfg(not(target_arch = "wasm32"))]` like the
// native-only imports around it — `build_clip_mask_bind_group` (shared by
// both the native `Renderer` and the wasm32-compiled
// `embedded::EmbeddedRenderer`) needs `create_buffer_init` on every
// target, same as `embedded.rs`'s own unconditional import of this trait.
use buffer_init::BufferInit as _;
#[cfg(all(winit_shell, not(target_arch = "wasm32")))]
use winit::window::Window;

#[cfg(not(target_arch = "wasm32"))]
use backdrop::{BackdropBlur, BackdropCompositeTarget};
#[cfg(not(target_arch = "wasm32"))]
use device_loss::{Bound, Kept, Present, Remake};
#[cfg(not(target_arch = "wasm32"))]
use disabled_layer::DisabledLayerCompositor;
#[cfg(not(target_arch = "wasm32"))]
use image::{build_image_pipeline_clip_masked, image_vertex_buffer, ImageTextures};
#[cfg(not(target_arch = "wasm32"))]
use scrim::{ScrimDraw, ScrimRenderer};
#[cfg(not(target_arch = "wasm32"))]
use shadow::{
    build_shadow_pipeline_clip_masked, shadow_vertex_buffer, shadow_vertices,
    shadow_vertices_for_range,
};
#[cfg(not(target_arch = "wasm32"))]
pub use shared::ApplicationRenderer;
#[cfg(not(target_arch = "wasm32"))]
use shared::{ApplicationGpu, SharedImageTextures};

#[cfg(not(target_arch = "wasm32"))]
use crate::render_command::{build_render_commands, classify_primitive, RenderCommand};
#[cfg(not(target_arch = "wasm32"))]
use crate::tessellation::{snap_stroked_quads, tessellate_primitives_with_scale};
use crate::types::QuadAA;
use crate::types::Rect;
#[cfg(not(target_arch = "wasm32"))]
use crate::types::{Affine2, Backdrop};
use crate::CornerRadii;
use crate::GuiTriangle;
#[cfg(not(target_arch = "wasm32"))]
use crate::Scene;
#[cfg(all(feature = "slug", not(target_arch = "wasm32")))]
use crate::TextSmoothing;
use mikui_core::error::MikuiError;
#[cfg(not(target_arch = "wasm32"))]
use mikui_text::TextSystem;

// Native-only: both only ever appear inside this module's `not(wasm32)`
// `Renderer` (`FontId` on `Renderer::slug_font_id`/`set_slug_font`,
// `SlugBlobCache` on its `slug_text_cache` handle). The
// wasm32/browser host (`render::embedded::EmbeddedRenderer`) threads its own
// equivalents through `mikui_web::canvas` (#374) instead of through this
// native-only `Renderer` type.
#[cfg(all(not(target_arch = "wasm32"), feature = "slug"))]
use mikui_text::{FontId, HintingMode};
#[cfg(all(not(target_arch = "wasm32"), feature = "slug"))]
use mikui_vector::SlugBlobCache;
// Cross-platform: `PathPaint`/`PlacedSlugGlyph`/`AdapterPlacedStroke`/
// `AdapterPlacedVectorPath` back `scene_slug_glyphs`/`vector_path_paints`
// below, which `render::embedded::EmbeddedRenderer` (wasm32-compatible)
// calls too — see that module's own `use super::{...}` — so these stay
// available on every target the `slug` feature builds for (#374).
// `PreparedSlug`, `SlugAdapter` and the glyph lists back only this module's
// native-only `Renderer` (`LaneDraw::Slug`, `LaneDraw::Glyphs`, `draw_pass_segment`'s `slug_adapter`
// parameter), so they stay `not(wasm32)`-gated alongside it.
#[cfg(feature = "slug")]
use mikui_vector2d_wgpu::{
    PathPaint, PlacedSlugGlyph, PlacedStroke as AdapterPlacedStroke,
    PlacedVectorPath as AdapterPlacedVectorPath,
};
#[cfg(all(not(target_arch = "wasm32"), feature = "slug"))]
use mikui_vector2d_wgpu::{PreparedSlug, PreparedSlugList, SlugAdapter, SlugDrawList, SlugRun};

/// A physical-pixel GPU scissor box: `(x, y, width, height)`, the same
/// shape [`resolved_scissor`] returns.
pub(crate) type ClipBox = (u32, u32, u32, u32);

/// A clip's resolved physical-pixel edges (`x0, y0, x1, y1`) — kept
/// separate from the `(x, y, width, height)` [`ClipBox`] shape until the
/// very end ([`PhysEdges::to_clip_box`]'s own empty-check + `u32` cast),
/// so intersecting two already-resolved clips is plain `f32::max`/`min`
/// on the edges and never risks a `width`/`height` underflow the way
/// subtracting two already-cast `u32`s could.
///
/// #504 sixth follow-up review, fourth round: resolved at *push* time now
/// (not deferred to draw time the way the previous round's `ClipEdges`
/// was) — see [`apply_clip_primitive`]'s own doc for the three-rule model
/// this backs: containment (plain [`crate::types::Primitive::PushClip`])
/// rounds each clip's own box independently, then intersects the result
/// with its ancestor's *already-physical* box as plain `f32::max`/`min`
/// on these edges — never by comparing or inheriting a rounding mode
/// across the ancestor/child boundary, which is what made the previous
/// two rounds' fixes fragile.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct PhysEdges {
    x0: f32,
    y0: f32,
    x1: f32,
    y1: f32,
}

impl PhysEdges {
    fn full_target(target_width: u32, target_height: u32) -> Self {
        Self {
            x0: 0.0,
            y0: 0.0,
            x1: target_width as f32,
            y1: target_height as f32,
        }
    }

    /// Plain integer-edge intersection — always a subset of both `self`
    /// and `other`, by construction, regardless of how either side's own
    /// edges were rounded. This is the entire containment guarantee: no
    /// special-casing, no comparing rounding modes, just `max`/`min`.
    fn intersect(self, other: Self) -> Self {
        Self {
            x0: self.x0.max(other.x0),
            y0: self.y0.max(other.y0),
            x1: self.x1.min(other.x1),
            y1: self.y1.min(other.y1),
        }
    }

    /// `None` when degenerate (`x1 <= x0 || y1 <= y0`) — checked before
    /// the `u32` cast so a negative width/height can never occur.
    fn to_clip_box(self) -> Option<ClipBox> {
        if self.x1 <= self.x0 || self.y1 <= self.y0 {
            return None;
        }
        Some((
            self.x0 as u32,
            self.y0 as u32,
            (self.x1 - self.x0) as u32,
            (self.y1 - self.y0) as u32,
        ))
    }

    /// Canonical degenerate value — any `x1 <= x0 || y1 <= y0` box works
    /// (see [`to_clip_box`]'s check and the degeneracy-propagation proof
    /// above), but a single named constant keeps every "narrows to
    /// nothing" call site as its own explicit decision rather than
    /// whatever happened to fall out of an edge computation.
    const EMPTY: Self = Self {
        x0: 0.0,
        y0: 0.0,
        x1: 0.0,
        y1: 0.0,
    };
}

/// A clip's exact *logical* edges (#504 sixth follow-up review, fifth
/// round), tracked alongside [`PhysEdges`] in lockstep — never collapsed
/// into physical pixels until a push's own narrowing against its ancestor
/// is already decided. This is the missing half of Rule 1: the fourth
/// round's `PushClip` handling rounded a pushed rect's own edges
/// independently (via [`outward_box`]) *before* ever comparing them to its
/// ancestor, then intersected the two already-physical boxes — which
/// means two clips that are genuinely disjoint (or merely touching) in
/// *logical* space can still produce a non-empty physical overlap,
/// because outward rounding pulls each one's own edge toward the other
/// before either side ever checks whether they were disjoint to begin
/// with. Named repro: ancestor logical `[0, 10.1)`, child logical `[10.3,
/// 20.3)` at 1.25x — logically disjoint (child starts *after* the
/// ancestor ends), but the ancestor's far edge outward-rounds to physical
/// `13` while the child's near edge outward-rounds to physical `12`,
/// producing a spurious non-empty `[12, 13)` scissor from what should be
/// nothing.
///
/// The fix: compute the *logical* intersection first (`LogicalEdges::
/// intersect`, plain `f32::max`/`f32::min`, no rounding at all), and only
/// round the result — once, via [`outward_round_edges`] — if that logical
/// intersection is non-empty. An empty logical intersection stays empty,
/// full stop, with no physical rounding ever applied to produce a
/// contradicting answer. `UNBOUNDED` stands in for "no ancestor pushed
/// yet" the same way [`PhysEdges::full_target`] does for the physical
/// stack, except genuinely unbounded (`±f32::INFINITY`) rather than a
/// finite margin: `f32::max`/`f32::min` compose exactly with infinities
/// (no precision loss, unlike a large-but-finite sentinel), and this type
/// is never converted to a `Rect` (whose `origin + size` reconstruction
/// would turn an infinite edge into `NaN` via `-inf + inf`), so there is
/// no path through which an infinite edge here can ever misbehave.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct LogicalEdges {
    x0: f32,
    y0: f32,
    x1: f32,
    y1: f32,
}

impl LogicalEdges {
    const UNBOUNDED: Self = Self {
        x0: f32::NEG_INFINITY,
        y0: f32::NEG_INFINITY,
        x1: f32::INFINITY,
        y1: f32::INFINITY,
    };

    fn from_rect(rect: Rect) -> Self {
        Self {
            x0: rect.origin.x,
            y0: rect.origin.y,
            x1: rect.width_end(),
            y1: rect.height_end(),
        }
    }

    /// Plain logical-edge intersection — exact, no rounding, composes
    /// correctly with `UNBOUNDED`'s infinities.
    fn intersect(self, other: Self) -> Self {
        Self {
            x0: self.x0.max(other.x0),
            y0: self.y0.max(other.y0),
            x1: self.x1.min(other.x1),
            y1: self.y1.min(other.y1),
        }
    }

    fn is_empty(self) -> bool {
        self.x1 <= self.x0 || self.y1 <= self.y0
    }
}

/// A draw's active clip (#336): already-physical [`PhysEdges`] resolved
/// at push time — `None` for an unclipped draw (see
/// [`apply_clip_primitive`] for how a clip that narrows to nothing is
/// represented instead, which is *not* this `None`). Cross-platform
/// (unlike [`LaneDraw`] below): both the native [`Renderer`] and the
/// wasm32-compatible [`embedded::EmbeddedRenderer`] carry this alongside
/// their own, separately-defined `LaneDraw` draw resources.
pub(crate) type ActiveClip = Option<PhysEdges>;

/// One active [`Primitive::PushClipRounded`] scope's own rounded-rect
/// parameters, in **logical pixels** — `node_scale` (an active rotation's
/// or `set_scale`'s own uniform scale factor) applied, but *not*
/// device-pixel-ratio-scaled (#511 second review round, bug 2: see
/// [`apply_clip_mask_primitive`]'s own doc for why DPR is applied once,
/// per-draw, in the fragment shader instead of baked in per-entry here).
/// `#[repr(C)]` + [`bytemuck::Pod`]: this is the exact byte layout the
/// GPU storage buffer upload copies verbatim (see `ui_triangles.wgsl`'s
/// matching `ClipMaskEntry` — field order and size must stay in lockstep
/// with that WGSL struct, not just this one).
#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq, Pod, Zeroable)]
pub(crate) struct ClipMaskEntry {
    pub(crate) center: [f32; 2],
    pub(crate) half_size: [f32; 2],
    /// `(top_left, top_right, bottom_right, bottom_left)` — the same
    /// field order [`CornerRadii`] uses CPU-side.
    pub(crate) radii: [f32; 4],
}

/// The rounded-clip mask active for a draw (#511): every independently-
/// active [`ClipMaskEntry`] scope currently open — an `Arc` so
/// `mask_stack.last().cloned()` (called once per draw command, not just
/// once per `PushClipRounded`) is a refcount bump, not a `Vec` copy.
///
/// #511 second review round, bug 1: previously a fixed two-entry window
/// that silently dropped the *outermost* active entry once a third
/// rounded clip nested inside two already-active ones — reproduced with
/// three overlapping `ScrollArea`s, the third push making an outer
/// corner that should still exclude a point wrongly admit it. There is no
/// cap now: every active ancestor's own `ClipMaskEntry` stays in this
/// `Vec` for as long as its `PushClipRounded`/`PopClip` scope is open,
/// uploaded as a storage buffer with a runtime-sized array (see
/// [`build_clip_mask_bind_group`]) rather than a fixed-capacity uniform
/// buffer, so there is no capacity to fall off of.
pub(crate) type ClipMask = std::sync::Arc<Vec<ClipMaskEntry>>;

/// The shared, non-allocating "no active rounded clip" [`ClipMask`] —
/// every empty-mask lookup (the overwhelming majority of draws: anything
/// outside a `ScrollArea`) clones this one cached `Arc` instead of
/// allocating a fresh empty `Vec`'s backing `Arc` control block each time.
pub(crate) fn empty_clip_mask() -> ClipMask {
    static EMPTY: std::sync::OnceLock<ClipMask> = std::sync::OnceLock::new();
    EMPTY
        .get_or_init(|| std::sync::Arc::new(Vec::new()))
        .clone()
}

#[cfg(test)]
mod clip_mask_tests {
    use super::*;

    #[test]
    fn clip_mask_entry_size_matches_wgsl_layout() {
        // See `ClipMaskEntry`'s own doc: this is the exact per-entry
        // stride `ui_triangles.wgsl`'s matching struct pins against.
        assert_eq!(std::mem::size_of::<ClipMaskEntry>(), 32);
    }

    #[test]
    fn empty_clip_mask_is_empty_and_shared() {
        let a = empty_clip_mask();
        let b = empty_clip_mask();
        assert!(a.is_empty());
        assert!(
            std::sync::Arc::ptr_eq(&a, &b),
            "every call must clone the same cached empty Arc, not allocate a fresh one"
        );
    }

    #[test]
    fn a_third_nested_rounded_clip_keeps_every_ancestor_entry() {
        // #511 second review round, bug 1's own regression at the data-
        // structure level (see the GPU pixel regression in `capture.rs`'s
        // `gpu` test module for the end-to-end version): pushing a third
        // scope must never drop the first.
        let mut mask_stack: Vec<ClipMask> = vec![empty_clip_mask()];
        let push = |mask_stack: &mut Vec<ClipMask>, cx: f32| {
            let mut entries = (**mask_stack.last().unwrap()).clone();
            entries.push(ClipMaskEntry {
                center: [cx, cx],
                half_size: [1.0, 1.0],
                radii: [0.0; 4],
            });
            mask_stack.push(std::sync::Arc::new(entries));
        };
        push(&mut mask_stack, 1.0);
        push(&mut mask_stack, 2.0);
        push(&mut mask_stack, 3.0);
        let mask = mask_stack.last().unwrap();
        assert_eq!(mask.len(), 3, "no capacity ever drops an ancestor entry");
        assert_eq!(mask[0].center, [1.0, 1.0], "the outermost entry survives");
        assert_eq!(mask[1].center, [2.0, 2.0]);
        assert_eq!(mask[2].center, [3.0, 3.0]);
    }
}

/// Update `mask_stack` from one `Clip`-lane primitive (#511) — the
/// rounded-mask counterpart to [`apply_clip_primitive`], maintained as a
/// *separate* stack by design (see that function's own doc for why):
/// `PushClip`/`PushSelectionPass` inherit whatever mask is already active
/// with no new entry (a plain or selection-pass clip adds no rounding of
/// its own, and inheriting is an `Arc` clone, not a `Vec` copy);
/// `PushClipRounded` appends one more active [`ClipMaskEntry`] (cloning
/// the ancestor `Vec` exactly once, to extend it) — logical-pixel
/// `rect`/`radii`, under an active rotation the same axis-aligned-
/// bounding-box fallback [`Affine2::transform_rect_bounds`] already gives
/// the plain rectangular scissor, `radii` scaled by the transform's own
/// uniform scale factor `node_scale` (exact under a pure scale, merely
/// approximate, like the AABB itself, under rotation) — but, unlike
/// before #511's second review round, **not** device-pixel-ratio-scaled
/// here: DPR is applied once per draw, in the fragment shader
/// (`clip_mask_coverage`'s own `frag_pos / vec2(dpr_x, dpr_y)`), the same
/// logical-space convention `quad_color`'s own circular-radius SDF test
/// already uses for an ordinary `Quad`'s rounded corner. Baking a single
/// scalar DPR (or `dpr_x.min(dpr_y)`, this function's prior bug) into a
/// *physical*-space radius instead would collapse an anisotropically-
/// scaled (`dpr_x != dpr_y`) circular logical radius into a smaller
/// circular physical one, rather than the true elliptical physical
/// footprint — reproduced with a 64x64 scene rendered into 128x64
/// physical pixels, where a radius-24 clip wrongly admitted a point the
/// equivalent rounded `Quad` correctly excluded. `PopClip` pops back to
/// whatever was active before the matching push, mirroring `clip_stack`'s
/// own balance.
pub(crate) fn apply_clip_mask_primitive(
    primitive: &crate::types::Primitive,
    mask_stack: &mut Vec<ClipMask>,
    transform: Option<&crate::types::ActiveTransform>,
) {
    let ancestor_mask = || mask_stack.last().cloned().unwrap_or_else(empty_clip_mask);
    match primitive {
        crate::types::Primitive::PushClipRounded(rect, radii) => {
            let screen_rect = transform_clip_rect(*rect, transform);
            let radii = transform_clip_radii(*radii, transform);
            let center = [
                (screen_rect.origin.x + screen_rect.width_end()) * 0.5,
                (screen_rect.origin.y + screen_rect.height_end()) * 0.5,
            ];
            let half_size = [screen_rect.size.width * 0.5, screen_rect.size.height * 0.5];
            let entry = ClipMaskEntry {
                center,
                half_size,
                radii: [
                    radii.top_left,
                    radii.top_right,
                    radii.bottom_right,
                    radii.bottom_left,
                ],
            };
            let mut entries = (*ancestor_mask()).clone();
            entries.push(entry);
            mask_stack.push(std::sync::Arc::new(entries));
        }
        crate::types::Primitive::PushClip(_) | crate::types::Primitive::PushSelectionPass(_, _) => {
            mask_stack.push(ancestor_mask());
        }
        crate::types::Primitive::PopClip => {
            mask_stack.pop();
        }
        _ => unreachable!(
            "classify_primitive routes only PushClip/PushSelectionPass/PushClipRounded/PopClip \
             to RenderLane::Clip"
        ),
    }
}

/// One frame's per-command GPU draw resource, built before the render pass so
/// it outlives the borrow. The renderer walks these in `Scene::primitives`
/// order so UI/bitmap triangles and Slug glyphs composite in scene paint order
/// (#66). On the `Triangles` lane both `UiTriangles` and `BitmapText` commands
/// share the UI pipeline; the `Slug` lane exists only under the feature.
///
/// `Backdrop` (#187) is the one variant that is not itself a prepared GPU
/// resource — it carries the primitive data only, because the GPU work it
/// needs (sampling the frame so far) can only happen once the UI pass
/// around it has been closed, at *draw* time, not at build time like every
/// other variant here. See [`Renderer::render`]'s execution loop.
#[cfg(not(target_arch = "wasm32"))]
enum LaneDraw {
    Triangles {
        buffer: wgpu::Buffer,
        vertex_count: u32,
        /// The clip active (#336) when this run's primitives were pushed,
        /// or `None` for an unclipped run — scissored at draw time in
        /// `draw_pass_segment`.
        clip: ActiveClip,
        /// The #511 rounded-clip mask bind group active when this run's
        /// primitives were pushed — [`Renderer::noop_clip_mask_bind_group`]'s
        /// clone for the common no-active-mask case, bound at
        /// `draw_pass_segment` time alongside `clip`'s own scissor.
        mask_bind_group: wgpu::BindGroup,
    },
    Backdrop {
        backdrop: Backdrop,
        clip: ActiveClip,
        mask: ClipMask,
        shadow: Option<Box<LaneDraw>>,
        transform: Option<Affine2>,
        coverage_scale_y: Option<f32>,
    },
    #[cfg(feature = "slug")]
    Slug(PreparedSlug, ActiveClip, wgpu::BindGroup),
    /// A run of glyphs in the buffers that the frame's text shares.
    #[cfg(feature = "slug")]
    Glyphs(SlugRun, ActiveClip, wgpu::BindGroup),
    /// One `Image` primitive's draw resources (#196): a 6-vertex quad plus
    /// the bind group [`ImageTextures::resolve`] resolved its source to.
    /// Unlike `Backdrop`, this needs no deferred GPU work at draw time —
    /// it samples its own independent texture, not the frame — so it is
    /// fully prepared up front like `Triangles`/`Slug`.
    Image {
        buffer: wgpu::Buffer,
        bind_group: wgpu::BindGroup,
        clip: ActiveClip,
        /// Same #511 rounded-clip mask role as `Triangles::mask_bind_group`,
        /// bound at `draw_pass_segment` time at a separate `@group` index
        /// from `bind_group`'s own texture/sampler (see `image.wgsl`).
        mask_bind_group: wgpu::BindGroup,
    },
    /// One `RenderCommand::Shadow` run's draw resources (#481 round 8): a
    /// batched vertex buffer covering every `Primitive::Shadow` in that
    /// run (see `shadow::shadow_vertices_for_range`), drawn through
    /// [`Renderer::shadow_pipeline`].
    Shadow {
        buffer: wgpu::Buffer,
        vertex_count: u32,
        clip: ActiveClip,
        /// Same #511 rounded-clip mask role as `Triangles::mask_bind_group`.
        mask_bind_group: wgpu::BindGroup,
    },
    /// Open an offscreen-layer-compositing scope (#533): see
    /// [`crate::types::Primitive::PushLayer`]. Like `Backdrop`, not a
    /// prepared GPU resource — the layer's own children are ordinary
    /// `Triangles`/`Image`/`Shadow`/`Slug` entries drawn (at build time)
    /// like any other, and [`Renderer::render`]'s own dispatch loop
    /// retargets them to the scratch layer at *draw* time by finding this
    /// marker's matching `PopLayer`.
    PushLayer(Rect, f32, ActiveClip),
    /// Close the most recently opened `PushLayer` scope and composite the
    /// scratch layer back. See [`crate::types::Primitive::PopLayer`].
    PopLayer,
    /// Dim and blur the frame so far. Like `Backdrop`, drawn by the dispatch
    /// loop between pass segments.
    Scrim(ScrimDraw),
}

#[cfg(not(target_arch = "wasm32"))]
impl LaneDraw {
    /// The clip for a draw that can be encoded in an ordinary render pass.
    /// The outer dispatch handles backdrop and layer boundaries.
    fn draw_clip(&self) -> Option<ActiveClip> {
        match self {
            LaneDraw::Triangles { clip, .. }
            | LaneDraw::Image { clip, .. }
            | LaneDraw::Shadow { clip, .. } => Some(*clip),
            #[cfg(feature = "slug")]
            LaneDraw::Slug(_, clip, _) | LaneDraw::Glyphs(_, clip, _) => Some(*clip),
            LaneDraw::Backdrop { .. }
            | LaneDraw::PushLayer(_, _, _)
            | LaneDraw::PopLayer
            | LaneDraw::Scrim(_) => None,
        }
    }
}

/// One clip mask bind group for equal rounded clips, kept for one frame. A
/// clipped list asks for the same mask at each of its draws.
#[cfg(not(target_arch = "wasm32"))]
struct FrameClipMasks<'a> {
    device: &'a wgpu::Device,
    layout: &'a wgpu::BindGroupLayout,
    noop: &'a wgpu::BindGroup,
    pixel_ratios: [f32; 2],
    /// By the bytes of the entries: separate pushes of one clip share.
    built: std::cell::RefCell<std::collections::HashMap<Box<[u8]>, wgpu::BindGroup>>,
    #[cfg(test)]
    per_draw: bool,
    #[cfg(test)]
    count: std::cell::Cell<u32>,
}

#[cfg(not(target_arch = "wasm32"))]
impl<'a> FrameClipMasks<'a> {
    fn new(
        device: &'a wgpu::Device,
        layout: &'a wgpu::BindGroupLayout,
        noop: &'a wgpu::BindGroup,
        pixel_ratios: [f32; 2],
    ) -> Self {
        Self {
            device,
            layout,
            noop,
            pixel_ratios,
            built: Default::default(),
            #[cfg(test)]
            per_draw: false,
            #[cfg(test)]
            count: Default::default(),
        }
    }

    fn get(&self, mask: &ClipMask) -> wgpu::BindGroup {
        if mask.is_empty() {
            return self.noop.clone();
        }
        let key: &[u8] = bytemuck::cast_slice(mask.as_slice());
        #[cfg(test)]
        if self.per_draw {
            self.built.borrow_mut().clear();
        }
        if let Some(group) = self.built.borrow().get(key) {
            return group.clone();
        }
        #[cfg(test)]
        self.count.set(self.count.get() + 1);
        let [dpr_x, dpr_y] = self.pixel_ratios;
        let group = build_clip_mask_bind_group(self.device, self.layout, mask, dpr_x, dpr_y);
        self.built.borrow_mut().insert(key.into(), group.clone());
        group
    }
}

/// Host-owned GPU and frame — borrowed-resources entry point for embedding
/// mikui inside a third-party `wgpu` host (#175). Parallel to [`SurfaceRenderer`]
/// (which configures the native surface for winit or AppKit): see
/// [`embedded::EmbeddedRenderer`], which owns neither and records its pass
/// into the host's own command encoder and texture view instead.
pub mod embedded;

/// Real backdrop blur (#187): the dedicated two-pass GPU pipeline behind
/// `Primitive::Backdrop`. See [`backdrop::BackdropBlur`] for the design and
/// its own GPU acceptance tests (gated the same way as the ones below).
///
/// Also used by [`embedded::EmbeddedRenderer::render_into_with_backdrop`]
/// with an explicit host snapshot, including on WebGPU.
mod backdrop;

mod buffer_init;
#[cfg(not(target_arch = "wasm32"))]
mod cull;
#[cfg(all(test, not(target_arch = "wasm32")))]
pub(crate) use cull::DrawSwitches;
#[cfg(not(target_arch = "wasm32"))]
use cull::{vertex_box, ClipCull};

#[doc(hidden)]
pub mod device_rules;

/// Offscreen-layer-compositing GPU resources behind `Primitive::PushLayer`/
/// `Primitive::PopLayer` composite disabled chrome at group opacity.
/// The standalone renderer composites against its live backdrop. The
/// encoded embedded renderer can isolate a layer in its own scratch target.
#[cfg(not(target_arch = "wasm32"))]
mod disabled_layer;

/// `Primitive::Scrim` over a sampleable target. Cross-platform: the windowed
/// and embedded renderers share it.
mod scrim;

#[cfg(not(target_arch = "wasm32"))]
mod device_loss;
#[cfg(not(target_arch = "wasm32"))]
#[cfg_attr(not(any(native_shell, target_os = "macos")), allow(unused_imports))]
pub(crate) use device_loss::{report, LostHandler};
#[cfg(all(test, feature = "gpu-tests", not(target_arch = "wasm32")))]
mod device_loss_tests;
#[cfg(all(test, not(target_arch = "wasm32")))]
mod gpu_limits_tests;
#[cfg(all(test, feature = "gpu-tests"))]
mod scrim_gpu;
#[cfg(not(target_arch = "wasm32"))]
mod shared;
#[cfg(all(test, feature = "gpu-tests", not(target_arch = "wasm32")))]
mod shared_state_tests;
#[cfg(all(test, feature = "gpu-tests", not(target_arch = "wasm32")))]
mod small_gpu_tests;

/// Textured-quad pipeline behind `Primitive::Image` (#196): the pipeline/
/// shader builders, the vertex-mapping math, and [`image::ImageTextures`]
/// (the decode/upload/cache + host-texture registry). **Cross-platform**
/// (#321, mirroring [`shadow`]'s
/// own cross-platform promotion in #481 round 8): both [`Renderer`] and
/// [`embedded::EmbeddedRenderer`] (the wasm32 `mikui-web` `webgpu-canvas`
/// host) wire this pipeline in, so an `Image` renders the same way through
/// either path rather than only in the standalone winit-owned renderer.
mod image;

/// Analytic signed-distance pipeline behind `Primitive::Shadow` (#481
/// round 8): the pipeline/shader builders and the per-fragment blurred-
/// rounded-rect vertex-mapping math. Unlike [`backdrop`]/[`image`] above,
/// **cross-platform, not native-only**: both [`Renderer`] and
/// [`embedded::EmbeddedRenderer`] (the wasm32 `mikui-web` `webgpu-canvas`
/// host) wire it in, so a shadow renders identically everywhere rather
/// than only in the standalone winit-owned renderer.
pub(crate) mod shadow;

/// Surfaceless offscreen renderer + readback harness (#106). Gated behind the
/// `offscreen` feature (implied by `gpu-tests`, see that feature's own doc in
/// `Cargo.toml`) so the displayless default CI `test` job needs no Vulkan
/// ICD; the dedicated Lavapipe GPU job enables `gpu-tests`. Reused by the #66
/// Slug and #67 font GPU acceptance tests, and by #354's headless capture
/// (below).
#[cfg(all(not(target_arch = "wasm32"), feature = "offscreen"))]
pub mod offscreen;

/// Headless screenshot capture (#354): composes [`embedded::EmbeddedRenderer`]
/// and a small dedicated `Primitive::Image` pass against
/// [`offscreen::OffscreenRenderer`]'s target, then a CPU-side sRGB encode (no
/// present pass off the windowed path). Gated the same as `offscreen` — it
/// draws into that module's harness and has no reason to exist without it.
/// Deliberately **not** gated on `gpu-tests`: a consumer that only wants to
/// call this (e.g. `examples/wgpu-screenshot`) must not also pull every GPU
/// acceptance test in this crate into its own `cargo test --workspace`.
#[cfg(all(not(target_arch = "wasm32"), feature = "offscreen"))]
pub mod capture;

/// Offscreen GPU acceptance tests for the Slug lane (#66). Compiled only in
/// test builds that enable both `gpu-tests` (the #106 surfaceless harness) and
/// `slug` (the adapter). They hand-author curve/band records — no font parser
/// (that is #67) — and run on the same Vulkan/Lavapipe contract as #106.
#[cfg(all(test, feature = "gpu-tests", feature = "slug"))]
mod slug_gpu;

#[cfg(all(
    test,
    not(target_arch = "wasm32"),
    feature = "gpu-tests",
    feature = "slug"
))]
mod quadratic_stroke_gpu;

/// Font-backed Slug GPU acceptance tests (#67 Phase 2) — the licensed Abel
/// fixture rendered through the real `SfntTextSystem` → #65 encoder → #66 lane
/// on #106's Lavapipe harness. Same dual gate as [`slug_gpu`].
#[cfg(all(test, feature = "gpu-tests", feature = "slug"))]
mod sfnt_slug_gpu;

/// Cross-consumer GPU acceptance test for the `button` component (#140,
/// Sprint 8 plan v2 §4.3 Tier 2B): vector-vs-triangulated readback on the same
/// Vulkan/Lavapipe harness. Same dual gate as [`slug_gpu`].
#[cfg(all(test, feature = "gpu-tests", feature = "slug"))]
mod button_vector_gpu;

/// Reference-adapter parity self-check for #157 Phase 1 — diffs mikui's Slug
/// output against the ratified `reference-harness/` goldens. Same dual gate
/// as [`slug_gpu`].
#[cfg(all(test, feature = "gpu-tests", feature = "slug"))]
mod slug_reference_parity;

/// Cross-consumer GPU acceptance test for the `dot` atom's circle (#142,
/// Sprint 8 Wave 2): the real vector-path circle vs. the real triangulated
/// quad fallback, rendered and read back through #106's harness. Same dual
/// gate as [`slug_gpu`].
#[cfg(all(test, feature = "gpu-tests", feature = "slug"))]
mod dot_vector_gpu;

/// Validation-enforcement regression guard (#153). A deliberate bind-group
/// buffer-size mismatch run through #106's harness — the CI gap-fix that
/// followed the #149 revert (`f8da740`). See the module docs for exactly what
/// this does and does not prove.
#[cfg(all(test, feature = "gpu-tests"))]
mod vvl_regression;

/// Linear-space blending GPU acceptance tests (#135). Render the real UI
/// pipeline into the linear intermediate format on #106's Lavapipe harness and
/// read back raw bytes to prove authored colors are linearized and alpha
/// blending composites in linear light. Gated on `gpu-tests` only (no font /
/// Slug dependency).
#[cfg(all(test, feature = "gpu-tests"))]
mod linear_blend_gpu;

/// Present-pass premultiplied-alpha GPU acceptance tests (#558 vibrancy
/// review round 4). Feeds a known premultiplied pixel directly into a
/// source texture and runs it through the real present pipeline
/// ([`build_present_pipeline`]), proving `fs_present`'s unpremultiply ->
/// encode -> re-premultiply round trip on real hardware. Gated on
/// `gpu-tests` only, same reasoning as [`linear_blend_gpu`].
#[cfg(all(test, feature = "gpu-tests"))]
mod present_premultiply_gpu;

// Isolated storage/present comparison for #464; never selects production formats.
#[cfg(all(test, feature = "gpu-tests"))]
mod precision_gpu;

// Native opaque scene / MSAA / present gate following the flat #708 probes.
#[cfg(all(test, feature = "gpu-tests", not(target_arch = "wasm32")))]
mod precision_opaque_gpu;

// Pins every WGSL copy of the sRGB transfer to `mikui-color` (#1242).
#[cfg(test)]
mod colour_transfer_pin;

// #464: exercise the real embedded dispatcher before exposing a storage opt-in.
#[cfg(all(test, feature = "gpu-tests", not(target_arch = "wasm32")))]
mod precision_embedded_gpu;

/// Cross-consumer GPU acceptance test for `Image` (#196): renders the real
/// textured-quad pipeline on #106's Lavapipe harness and reads back pixels,
/// proving both source paths render, both fit modes behave correctly, and
/// the rounded clip has no seam around the curve. Gated on `gpu-tests` only
/// — the `Image` pipeline has no `slug`-feature dependency.
#[cfg(all(test, feature = "gpu-tests"))]
mod image_gpu;

/// Cross-consumer integration test for `card` (#141, Sprint 8 plan v2 §4.3):
/// renders `components::card`'s triangulated and vector lanes on #106's
/// Lavapipe harness and reads back pixels, proving the vector lane's rounded
/// corners actually differ from the triangulated lane's square ones. Same
/// dual gate as [`slug_gpu`] (`gpu-tests` for the harness, `slug` for the
/// `VectorPath` lane + `SlugAdapter`).
#[cfg(all(test, feature = "gpu-tests", feature = "slug"))]
mod card_vector_gpu;

/// Pixel-level regression test for `NodeKind::Card`'s elevation shadow
/// (#430): renders the real `components::card` entry point with
/// the two-layer card of `card_shadow_fixture` and reads back pixels, proving
/// the shadow halo is a genuinely measurable multi-pixel band, not merely
/// present-but-imperceptible in the scene. Same dual gate as
/// [`shadow_vector_gpu`].
#[cfg(all(test, feature = "gpu-tests", feature = "slug"))]
mod card_shadow_vector_gpu;

#[cfg(all(test, not(target_arch = "wasm32")))]
mod card_ring_cull_tests;
/// The shadowed card that the tests of the shadow renderer paint.
#[cfg(all(test, feature = "gpu-tests"))]
mod card_shadow_fixture;

/// Pixel regression tests for `VectorPath` fill-rule and local-transform
/// semantics (#304): same-winding nested contours punch a hole under
/// even-odd and stay solid under non-zero, and a path-local `Affine2`
/// actually moves the rendered fill. Same dual gate as [`slug_gpu`].
#[cfg(all(test, feature = "gpu-tests", feature = "slug"))]
mod vector_path_fill_rule_gpu;

/// Preferred MSAA sample count for the UI pass. Storage selection preserves
/// the count supported by the legacy format and the disabled-layer shaders.
#[cfg(not(target_arch = "wasm32"))]
const MSAA_SAMPLE_COUNT_PREF: u32 = 4;

/// Storage for transparent windows and the opaque compatibility fallback.
#[cfg(not(target_arch = "wasm32"))]
const INTERMEDIATE_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Rgba8Unorm;

/// sRGB storage preserves near-black precision while attachment blending and
/// shader sampling still operate in linear light.
#[cfg(not(target_arch = "wasm32"))]
const OPAQUE_INTERMEDIATE_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Rgba8UnormSrgb;

/// Outcome of a single `Renderer::render` call. Mirrors the upstream
/// reference's contract so the event-loop shell knows when to reconfigure
/// the surface vs. just drive another frame.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum RenderOutcome {
    /// Frame was submitted and presented.
    Drawn,
    /// Frame was skipped because the surface was not ready
    /// (timeout / occluded / validation). The next redraw should retry.
    Skipped,
    /// The surface is outdated or lost; caller must call `resize` (or
    /// reconfigure) before the next render.
    NeedsReconfigure,
    /// The graphics device is lost and nothing was drawn. The renderer
    /// replaces it as it goes on being drawn:
    /// [`SurfaceRenderer::redraw_at`] says when to draw again.
    DeviceLost,
}

/// Native renderer for a winit-owned window.
#[cfg(all(winit_shell, not(target_arch = "wasm32")))]
pub type Renderer = SurfaceRenderer<'static, Arc<Window>>;

/// Without winit the shell never builds its own window renderer. The
/// owned AppKit host presents through [`AppKitRenderer`].
#[cfg(all(native_shell, not(winit_shell)))]
pub type Renderer = SurfaceRenderer<'static, ()>;

/// The same renderer with a main-thread lease on an AppKit content view.
#[cfg(target_os = "macos")]
pub type AppKitRenderer<'window> =
    SurfaceRenderer<'window, &'window mikui_native::appkit::AppKitWindow>;

/// The same renderer on the view of a UIKit window, on the main thread.
#[cfg(uikit_shell)]
pub(crate) type UIKitRenderer = SurfaceRenderer<'static, &'static mikui_native::uikit::UIKitWindow>;

/// Shared native surface configuration, GPU resources and presentation.
/// The surface drops before the window lease, including during unwinding.
#[cfg(not(target_arch = "wasm32"))]
#[derive(Debug)]
pub struct SurfaceRenderer<'window, W> {
    // In drop order: what belongs to the device, the surface, the window.
    /// `None` while the device is lost.
    bound: Option<Bound>,
    /// `None` while the device is lost, except on macOS.
    surface: Option<wgpu::Surface<'window>>,
    kept: Kept,
    application: ApplicationRenderer,
    /// Makes the surface again where it is dropped with its device.
    remake: Option<Remake>,
    /// A device this window could not be built on, and why until it is told.
    failed: std::sync::Weak<Present>,
    unserved: Option<String>,
    _window: W,
}

// The window renderer stays `Send` and `Sync`. GPU tests are left out of the
// `Sync` half: `BackdropBlur` then carries `Cell` probes.
#[cfg(not(target_arch = "wasm32"))]
const _: () = {
    const fn send<T: Send>() {}
    #[cfg(not(all(test, feature = "gpu-tests")))]
    const fn sync<T: Sync>() {}
    send::<SurfaceRenderer<'static, ()>>();
    #[cfg(not(all(test, feature = "gpu-tests")))]
    sync::<SurfaceRenderer<'static, ()>>();
};

/// GPU state and draw dispatcher for a native window frame. The caller owns
/// acquisition and presentation, so GPU tests can use an ordinary texture.
#[cfg(not(target_arch = "wasm32"))]
#[derive(Debug)]
struct NativeFrame {
    #[cfg(test)]
    switches: DrawSwitches,
    /// Where the text of the last frame put its ink.
    #[cfg(feature = "slug")]
    ink_boxes: cull::InkBoxes,
    device: wgpu::Device,
    queue: wgpu::Queue,
    /// Effective MSAA sample count for the UI pass. `1` on adapters that
    /// don't support 4× MSAA for the intermediate and disabled-layer passes.
    sample_count: u32,
    ui_pipeline: wgpu::RenderPipeline,
    /// Shared layout for every #511 clip-masked pipeline's bind group
    /// (one fragment-visible storage buffer — see
    /// [`build_clip_mask_bind_group_layout`]). Held so a per-draw mask
    /// bind group can be built against it without rebuilding the layout
    /// every frame.
    clip_mask_bind_group_layout: wgpu::BindGroupLayout,
    /// An empty-[`ClipMask`] bind group, built once and cheaply cloned
    /// (`wgpu::BindGroup` clones are a handle, not a GPU resource copy)
    /// for every draw with no active rounded clip — the overwhelming
    /// majority. Avoids allocating a fresh tiny storage buffer per draw
    /// for the common unclipped case; the draws under a real
    /// `Primitive::PushClipRounded` share one per frame, see
    /// [`FrameClipMasks`].
    noop_clip_mask_bind_group: wgpu::BindGroup,
    /// Backing texture for [`Self::intermediate_view`] (#533) — held
    /// alongside the view only so [`DisabledLayerCompositor::composite`] can
    /// snapshot it via `copy_texture_to_texture`, which needs a
    /// `&wgpu::Texture`; every other reader still goes through
    /// [`Self::intermediate_view`]. Recreated alongside it on resize.
    intermediate_texture: wgpu::Texture,
    /// Intermediate color target every lane composites into in linear light.
    /// Recreated on resize. The present pass samples its linear values.
    intermediate_view: wgpu::TextureView,
    /// Full-screen pass that reads [`Self::intermediate_view`] and writes the
    /// surface, applying the linear→sRGB encode when the surface is UNORM.
    present_pipeline: wgpu::RenderPipeline,
    /// Layout for the present bind group (intermediate texture + sampler +
    /// encode-flag uniform). Held so the bind group can be rebuilt on resize.
    present_bind_group_layout: wgpu::BindGroupLayout,
    /// Sampler for the 1:1 intermediate→surface blit. Nearest/clamp — the blit
    /// is size-matched so no filtering is required.
    present_sampler: wgpu::Sampler,
    /// Uniform carrying the present pass's `encode_srgb` flag (`1` when the
    /// surface is UNORM and the shader must apply the OETF; `0` when the sRGB
    /// surface encodes on write). Fixed for the surface's lifetime.
    present_flags_buffer: wgpu::Buffer,
    /// Present bind group binding the current [`Self::intermediate_view`].
    /// Rebuilt whenever the intermediate view is recreated (resize).
    present_bind_group: wgpu::BindGroup,
    /// Linearized window-clear color actually cleared every frame. Defaults
    /// (#549 follow-up review) to [`crate::theme::WgpuTheme::default`]'s own
    /// `tokens.surface` — this constructor has no theme parameter of its
    /// own, so this is the best a caller who never overrides it gets, but it
    /// must actually match the library default theme (not this crate's old,
    /// unrelated, theme-independent `native_clear_color` literal), or any
    /// direct `Renderer` consumer that renders default-themed content
    /// without ever calling [`Self::set_clear_color`] hits the exact
    /// unreadable-page bug this whole flip exists to fix. A real
    /// [`WgpuApp`](crate::app::WgpuApp) window overrides this again right
    /// after construction (and on every
    /// [`WgpuApp::set_theme`](crate::app::WgpuApp::set_theme) call) with its
    /// *own* theme, which may differ from the library default — so a real
    /// window always clears to a color that actually matches whatever its
    /// app's theme paints. See [`Self::set_clear_color`].
    clear_color: wgpu::Color,
    /// Whether this renderer's surface/clear ended up actually configured
    /// for real alpha transparency — set once at construction from
    /// [`effective_transparent`]'s own return (#558 vibrancy review round
    /// 10, Finding 1), never the raw `transparent` parameter [`Self::new`]
    /// was *asked* for: a caller can request `transparent: true` on a
    /// surface that doesn't advertise the real alpha-compositing mode
    /// this backend needs (`PostMultiplied` on Metal, `PreMultiplied`
    /// everywhere else — #558 vibrancy review round 15, Finding 1), which
    /// falls back to an ordinarily-opaque `wgpu::CompositeAlphaMode::
    /// Opaque` (see [`pick_alpha_mode`]'s own doc) — this field reflects
    /// that fallback,
    /// so [`Self::is_transparent`] always tells the truth about whether
    /// alpha genuinely reaches the compositor, not merely what was asked
    /// for. When `true`, [`Self::set_clear_color`] keeps `color`'s own
    /// alpha instead of forcing it to `1.0` (e.g. so a macOS
    /// `NSVisualEffectView` installed behind this window, via
    /// [`crate::app::apply_vibrancy`], shows through wherever a frame's
    /// alpha is less than `1.0`).
    transparent: bool,
    /// Multisampled color attachment the UI pass renders into when
    /// `sample_count > 1`. Resolves into the **linear intermediate** target at
    /// end-of-pass. `None` on the 1× fallback, where the UI pass writes the
    /// intermediate view directly.
    msaa_color_view: Option<wgpu::TextureView>,
    /// Real backdrop blur GPU resources (#187), built against the linear
    /// intermediate's format. Resized alongside [`Self::intermediate_view`].
    backdrop_blur: BackdropBlur,
    /// Offscreen-layer-compositing GPU resources (#533), built against the
    /// linear intermediate's format and the UI pass's own MSAA
    /// `sample_count` (its scratch layer must accept exactly the same
    /// draws [`Self::ui_pipeline`]/[`Self::image_pipeline`]/
    /// [`Self::shadow_pipeline`] issue). Resized alongside
    /// [`Self::intermediate_view`].
    disabled_layer: DisabledLayerCompositor,
    /// Built on the first scrim, so a window without a modal pays nothing.
    scrim: Option<ScrimRenderer>,
    /// Textured-quad pipeline for `Primitive::Image` (#196), built against
    /// the linear intermediate's format — same reasoning as
    /// [`Self::ui_pipeline`].
    image_pipeline: wgpu::RenderPipeline,
    /// Decode/upload cache + host-texture registry backing
    /// [`Renderer::register_texture`] and every `Image` draw. Persists
    /// across frames and resizes — resolution has no bearing on a
    /// texture's own pixels.
    image_textures: SharedImageTextures,
    /// The number of this window's last frame in the shared `image_textures`.
    image_frame: std::sync::Arc<std::sync::atomic::AtomicU64>,
    /// Analytic signed-distance pipeline for `Primitive::Shadow` (#481
    /// round 8), built against the linear intermediate's format — same
    /// reasoning as [`Self::ui_pipeline`]/[`Self::image_pipeline`]. Unlike
    /// those two, also present on [`embedded::EmbeddedRenderer`] — see
    /// [`shadow`]'s own module doc.
    shadow_pipeline: wgpu::RenderPipeline,
    /// Native Slug glyph adapter (#66), present only when the `slug` feature is
    /// enabled. Built against the intermediate format and invoked inside the UI
    /// render pass so Slug glyphs composite in scene paint order. Off-feature
    /// builds never construct it (v0.9.3 bitmap-only behavior).
    #[cfg(feature = "slug")]
    slug_adapter: std::sync::Arc<SlugAdapter>,
    /// The registered face component text routes through the Slug lane
    /// against, or `None` to keep every component render pass on the bitmap
    /// lane (#171 Part B.2). Set via [`Renderer::set_slug_font`]; `None` by
    /// default, so the wgpu-with-`slug` build stays byte-identical to the
    /// pre-#171 bitmap-only renderer until a caller opts a font in.
    #[cfg(feature = "slug")]
    slug_font_id: Option<FontId>,
    /// Bold-weight counterpart of `slug_font_id` (#434) — the registered
    /// face a `font-semibold`/`font-bold`-resolving
    /// [`crate::types::FontWeight::Bold`] run routes through, or `None` to
    /// fall back to `slug_font_id`'s own (regular) face. Set via
    /// [`Renderer::set_slug_font_bold`]; mirrors [`embedded::EmbeddedRenderer`]'s
    /// own `slug_font_id_bold` field.
    #[cfg(feature = "slug")]
    slug_font_id_bold: Option<FontId>,
    /// Medium-weight counterpart of `slug_font_id` (#434) — the registered
    /// face a themed `Button` label (always
    /// [`crate::types::FontWeight::Medium`]) routes through, or `None` to
    /// fall back to `slug_font_id`'s own (regular) face. Set via
    /// [`Renderer::set_slug_font_medium`]; mirrors [`embedded::EmbeddedRenderer`]'s
    /// own `slug_font_id_medium` field.
    #[cfg(feature = "slug")]
    slug_font_id_medium: Option<FontId>,
    /// Grid-fitting mode component text is laid out under on the Slug lane
    /// (#261). Set via [`Renderer::set_slug_hinting`]; `HintingMode::None`
    /// by default, so hinting stays opt-in and every caller that never
    /// touches this field keeps the exact pre-#261 render output.
    #[cfg(feature = "slug")]
    slug_hinting: HintingMode,
    #[cfg(feature = "slug")]
    text_smoothing: Option<TextSmoothing>,
    /// Persistent Slug blob cache backing #171 Part B.2's component call site
    /// ([`crate::slug_text::expand_slug_text`]). Held across frames so a warm
    /// cache never re-decodes or re-encodes an already-seen glyph (#171
    /// acceptance: "cache-hit path preserved").
    #[cfg(feature = "slug")]
    slug_text_cache: std::sync::Arc<std::sync::Mutex<SlugBlobCache>>,
}

#[cfg(all(winit_shell, not(target_arch = "wasm32")))]
impl Renderer {
    /// Async constructor — requests an adapter, creates the device + queue,
    /// configures the surface, builds the UI pipeline.
    ///
    /// `transparent` (#558 vibrancy review Finding 2): when `true`, the
    /// surface is configured with a real alpha-compositing mode when the
    /// adapter/surface combination advertises one —
    /// `wgpu::CompositeAlphaMode::PostMultiplied` on Metal,
    /// `PreMultiplied` on every other backend (#558 vibrancy review round
    /// 15, Finding 1: `PostMultiplied` is only this renderer's already-
    /// premultiplied shader output's own real match on Metal's own
    /// non-standard handling of it — see `pick_alpha_mode`'s own doc for
    /// why) — falling back to opaque, with a warning, if it advertises
    /// neither, and
    /// [`Self::set_clear_color`] stops forcing the clear alpha to `1.0` —
    /// so a frame's own alpha actually reaches the window compositor
    /// instead of being discarded. Pass `false` for the ordinary opaque
    /// window every caller got before this parameter existed. **Breaking
    /// (pre-1.0):** this constructor gained a parameter; every caller must
    /// pass a value (`false` reproduces the old behavior exactly).
    ///
    /// The window is an application of its own; see [`Self::new_in`].
    pub async fn new(window: Arc<Window>, transparent: bool) -> Result<Self, MikuiError> {
        Self::new_in(&ApplicationRenderer::default(), window, transparent).await
    }

    /// [`Self::new`] for a window of `application`, reusing the device and
    /// caches its earlier windows built.
    #[doc(hidden)]
    pub async fn new_in(
        application: &ApplicationRenderer,
        window: Arc<Window>,
        transparent: bool,
    ) -> Result<Self, MikuiError> {
        let size = window.inner_size();
        let width = size.width.max(1);
        let height = size.height.max(1);

        let instance = application.instance(wgpu::Instance::default);
        let surface = instance
            .create_surface(window.clone())
            .map_err(|e| MikuiError::initialization(format!("create_surface failed: {e}")))?;

        let remake = {
            let window = window.clone();
            Remake(Box::new(move |instance| {
                instance.create_surface(window.clone()).ok()
            }))
        };
        // Only Wayland needs the scale. On macOS and iOS winit waits for the
        // main thread to answer, which may itself wait for this renderer.
        let wayland = cfg!(all(
            unix,
            not(target_vendor = "apple"),
            not(target_os = "android")
        ));
        let scale = if wayland {
            let window = window.clone();
            device_loss::Scale(Box::new(move || window.scale_factor()))
        } else {
            device_loss::Scale::any()
        };
        Self::from_surface(
            application,
            window,
            instance,
            surface,
            Kept::new((width, height), scale, transparent),
            Some(remake),
        )
        .await
    }
}

#[cfg(target_os = "macos")]
impl<'window> AppKitRenderer<'window> {
    /// Attach to the retained content view at its current backing extent.
    /// Call on process main with a visible, nonempty window.
    ///
    /// The window is an application of its own; see [`Self::for_appkit_in`].
    pub fn for_appkit(
        window: &'window mikui_native::appkit::AppKitWindow,
    ) -> Result<Self, MikuiError> {
        Self::for_appkit_in(&ApplicationRenderer::default(), window)
    }

    /// [`Self::for_appkit`] for a window of `application`, reusing the device
    /// and caches its earlier windows built.
    #[doc(hidden)]
    #[allow(unsafe_code)]
    pub fn for_appkit_in(
        application: &ApplicationRenderer,
        window: &'window mikui_native::appkit::AppKitWindow,
    ) -> Result<Self, MikuiError> {
        use wgpu::rwh::{
            AppKitDisplayHandle, AppKitWindowHandle, RawDisplayHandle, RawWindowHandle,
        };

        let view = window.content_view();
        let [width, height] = view.metrics().backing_size.map(|size| size.round() as u32);
        if window.is_occluded() || width == 0 || height == 0 {
            return Err(MikuiError::initialization("AppKit window unavailable"));
        }
        let instance = application.instance(|| {
            wgpu::Instance::new(wgpu::InstanceDescriptor {
                backends: wgpu::Backends::METAL,
                ..wgpu::InstanceDescriptor::new_without_display_handle()
            })
        });
        // SAFETY: AppKitWindow retains this NSView even after close. The
        // typed lease ties surface use and destruction to that borrow and
        // prevents sending the renderer (or its construction) off main.
        let surface = unsafe {
            instance.create_surface_unsafe(wgpu::SurfaceTargetUnsafe::RawHandle {
                raw_display_handle: Some(RawDisplayHandle::AppKit(AppKitDisplayHandle::new())),
                raw_window_handle: RawWindowHandle::AppKit(AppKitWindowHandle::new(view.as_raw())),
            })
        }
        .map_err(|e| MikuiError::initialization(format!("create_surface failed: {e}")))?;
        let mut kept = Kept::new((width, height), device_loss::Scale::any(), false);
        kept.bounded_drawables = true;
        // AppKit keeps its surface across devices: nothing remakes it.
        pollster::block_on(Self::from_surface(
            application,
            window,
            instance,
            surface,
            kept,
            None,
        ))
    }

    #[allow(unsafe_code)]
    pub(crate) fn drawable_timeout_enabled(&self) -> bool {
        let surface = self.surface.as_ref().expect("AppKit keeps its surface");
        // SAFETY: sample the live AppKit layer under its HAL lock.
        let metal = unsafe { surface.as_hal::<wgpu::hal::api::Metal>() }.unwrap();
        let layer = metal.render_layer().lock();
        layer.allowsNextDrawableTimeout()
    }
}

#[cfg(uikit_shell)]
impl UIKitRenderer {
    /// Draw in the view of `window`, whose layer is a `CAMetalLayer`, at a size
    /// that is not empty.
    #[allow(unsafe_code)]
    pub(crate) fn for_uikit_in(
        application: &ApplicationRenderer,
        window: &'static mikui_native::uikit::UIKitWindow,
        [width, height]: [u32; 2],
    ) -> Result<Self, MikuiError> {
        use wgpu::rwh::{RawDisplayHandle, RawWindowHandle, UiKitDisplayHandle, UiKitWindowHandle};

        let instance = application.instance(|| {
            wgpu::Instance::new(wgpu::InstanceDescriptor {
                backends: wgpu::Backends::METAL,
                ..wgpu::InstanceDescriptor::new_without_display_handle()
            })
        });
        // SAFETY: the view lives as long as the process. The lease on its
        // window is not `Send`, which keeps the renderer on the main thread.
        let surface = unsafe {
            instance.create_surface_unsafe(wgpu::SurfaceTargetUnsafe::RawHandle {
                raw_display_handle: Some(RawDisplayHandle::UiKit(UiKitDisplayHandle::new())),
                raw_window_handle: RawWindowHandle::UiKit(UiKitWindowHandle::new(window.view())),
            })
        }
        .map_err(|e| MikuiError::initialization(format!("create_surface failed: {e}")))?;
        let mut kept = Kept::new((width, height), device_loss::Scale::any(), false);
        kept.bounded_drawables = true;
        // The surface stays across devices: nothing remakes it.
        pollster::block_on(Self::from_surface(
            application,
            window,
            instance,
            surface,
            kept,
            None,
        ))
    }
}

#[cfg(not(target_arch = "wasm32"))]
impl<'window, W> SurfaceRenderer<'window, W> {
    // Both window owners share this constructor. An embedded-only build on
    // other platforms has neither owner, but still shares the frame helpers.
    #[cfg_attr(not(any(winit_shell, target_os = "macos")), allow(dead_code))]
    async fn from_surface(
        application: &ApplicationRenderer,
        window: W,
        instance: &wgpu::Instance,
        surface: wgpu::Surface<'window>,
        kept: Kept,
        remake: Option<Remake>,
    ) -> Result<Self, MikuiError> {
        let present = application.open(application.now(), instance, Some(&surface))?;
        // Also for a window that opens without a device.
        #[cfg(any(target_os = "macos", target_os = "ios"))]
        if kept.bounded_drawables {
            enable_drawable_timeout(&surface);
        }
        let mut renderer = Self {
            bound: None,
            surface: Some(surface),
            kept,
            application: application.clone(),
            remake,
            failed: Default::default(),
            unserved: None,
            _window: window,
        };
        match present {
            Some(present) => {
                if let Err(error) = renderer.bind(present.clone()) {
                    if !present.probe() {
                        return Err(error);
                    }
                    renderer.release();
                }
            }
            None => renderer.release(),
        }
        Ok(renderer)
    }

    /// Select the registered [`FontId`] component text (every widget renders
    /// through exactly one [`crate::Primitive::Text`] seam)
    /// should route through the Slug lane against, or `None` to keep the
    /// bitmap lane as the sole path (#171 Part B.2's feature-gated
    /// selection). Per glyph/run that still can't be drawn as Slug — the
    /// font has no outline for it, or extraction fails — falls back to the
    /// bitmap lane automatically; the widget as a whole always renders.
    #[cfg(feature = "slug")]
    pub fn set_slug_font(&mut self, font_id: Option<FontId>) {
        self.kept.fonts[0] = font_id;
        self.apply_kept();
    }

    /// Select the bold-weight counterpart of [`Self::set_slug_font`] — the
    /// registered face a `font-semibold`/`font-bold`-resolving
    /// [`crate::types::FontWeight::Bold`] run routes through, or `None` to
    /// fall back to `slug_font_id`'s own (regular) face (#434). `font_id`
    /// must already be registered on whatever [`TextSystem`] this
    /// renderer's `render` call draws against, same contract
    /// [`Self::set_slug_font`] has for the regular face. Mirrors
    /// [`embedded::EmbeddedRenderer::set_slug_font_bold`].
    #[cfg(feature = "slug")]
    pub fn set_slug_font_bold(&mut self, font_id: Option<FontId>) {
        self.kept.fonts[1] = font_id;
        self.apply_kept();
    }

    /// Select the medium-weight counterpart of [`Self::set_slug_font`] —
    /// the registered face a themed `Button` label (always
    /// [`crate::types::FontWeight::Medium`]) routes through, or `None` to
    /// fall back to `slug_font_id`'s own (regular) face (#434). `font_id`
    /// must already be registered on whatever [`TextSystem`] this
    /// renderer's `render` call draws against, same contract
    /// [`Self::set_slug_font`] has for the regular face. Mirrors
    /// [`embedded::EmbeddedRenderer::set_slug_font_medium`].
    #[cfg(feature = "slug")]
    pub fn set_slug_font_medium(&mut self, font_id: Option<FontId>) {
        self.kept.fonts[2] = font_id;
        self.apply_kept();
    }

    /// Select the grid-fitting mode component text is laid out under on the
    /// Slug lane (#261). `HintingMode::None` (the default) keeps every
    /// existing caller's render output byte-identical; a caller that opts
    /// into `Light` gets grid-fit glyph outlines for every subsequent frame.
    #[cfg(feature = "slug")]
    pub fn set_slug_hinting(&mut self, hinting: HintingMode) {
        self.kept.hinting = hinting;
        self.apply_kept();
    }

    /// Select how heavy text on the Slug lane is drawn from the next frame on.
    /// Until it is called, nothing is weighed, not even a part of a scene
    /// that asks for [`TextSmoothing::Auto`].
    #[cfg(feature = "slug")]
    pub fn set_text_smoothing(&mut self, smoothing: TextSmoothing) {
        self.kept.smoothing = Some(smoothing);
        self.apply_kept();
    }

    /// Effective MSAA sample count picked at adapter probe time. `1` when
    /// the renderer fell back to no anti-aliasing on this device. The last
    /// one while the device is lost, and `1` before there was one.
    pub fn sample_count(&self) -> u32 {
        self.kept.sample_count
    }

    /// Register a GPU texture a host already created on this renderer's
    /// own [`Self::device`]/[`Self::queue`] — "already in VRAM" (#196) —
    /// returning the [`mikui_runtime::TextureHandle`] an `Image::from_texture`
    /// call embeds into the tree. `view` must be a `D2`, non-multisampled,
    /// filterable-float view (`TextureSampleType::Float { filterable: true
    /// }` — an ordinary color texture qualifies; a depth/stencil or
    /// non-filterable-integer format does not) — the same shape the
    /// image pipeline's bind group layout requires for every draw. Its
    /// format should also be (or be an `*Srgb` reinterpretation of) an
    /// sRGB format, so sampling it linearizes the same way a
    /// decoded-bytes `Image`'s texture does — see
    /// [`mikui_core::components::Image::from_texture`]'s own docs.
    ///
    /// A registration lasts as long as its device. After a loss the old
    /// handle draws nothing: make the texture again on the new
    /// [`Self::device`] and register it. While the device is lost, the
    /// returned handle draws nothing either.
    pub fn register_texture(&mut self, view: &wgpu::TextureView) -> mikui_runtime::TextureHandle {
        mikui_runtime::TextureHandle(match &self.bound {
            Some(bound) if !bound.is_lost() => bound
                .frame
                .image_textures
                .register_host_texture(&bound.frame.device, view),
            _ => self.application.unused_texture_handle(),
        })
    }

    /// Drop a previously-registered texture's bind group. A no-op if
    /// `handle` was never registered or was already unregistered — a host
    /// tearing down a texture it owns is not obligated to call this first,
    /// but doing so frees the bind group promptly instead of only on the
    /// next [`Self::register_texture`] cache churn.
    pub fn unregister_texture(&mut self, handle: mikui_runtime::TextureHandle) {
        if let Some(bound) = &self.bound {
            bound.frame.image_textures.unregister_host_texture(handle.0);
        }
    }

    /// The `wgpu::Device` this renderer owns — a host building its own GPU
    /// texture to pass to [`Self::register_texture`] creates it against
    /// this device (and its matching [`Self::queue`]), the same way an
    /// embedded host's own resources must share
    /// [`embedded::EmbeddedRenderer`]'s borrowed device.
    ///
    /// `None` while the device is lost. A new device follows, on which the
    /// host makes its resources again.
    pub fn device(&self) -> Option<&wgpu::Device> {
        self.usable().map(|bound| &bound.frame.device)
    }

    /// The `wgpu::Queue` paired with [`Self::device`].
    pub fn queue(&self) -> Option<&wgpu::Queue> {
        self.usable().map(|bound| &bound.frame.queue)
    }

    fn usable(&self) -> Option<&Bound> {
        self.bound.as_ref().filter(|bound| !bound.is_lost())
    }

    fn apply_kept(&mut self) {
        if let Some(bound) = &mut self.bound {
            self.kept.apply(&mut bound.frame);
        }
    }

    /// The window's size in physical pixels, as last given. The surface is
    /// smaller where a side is longer than the device's largest texture.
    pub fn size(&self) -> (u32, u32) {
        self.kept.size
    }

    /// Reconfigure the surface (and the MSAA color attachment when
    /// applicable) for a new window size. No-op on `0×N` or `N×0` — wgpu
    /// refuses those. A window larger than the device's largest texture is
    /// drawn at a lower resolution, both sides by the same factor up to
    /// rounding.
    pub fn resize(&mut self, width: u32, height: u32) {
        let Some((width, height)) = clamp_resize(width, height) else {
            return;
        };
        self.kept.size = (width, height);
        let Some(bound) = self.bound.as_mut().filter(|bound| !bound.present.probe()) else {
            return;
        };
        let (width, height) = self.application.fit_window(&bound.frame.device, &self.kept);
        bound.config.width = width;
        bound.config.height = height;
        // The surface first: a size it refuses may not fit the targets either.
        self.reconfigure();
        if let Some(bound) = &mut self.bound {
            bound.frame.resize(width, height);
        }
    }

    /// Configure the surface again. A window whose surface is refused goes on
    /// without the device, as when a new device cannot serve it.
    fn reconfigure(&mut self) {
        let (Some(surface), Some(bound)) = (&self.surface, &self.bound) else {
            return;
        };
        let bounded = self.kept.bounded_drawables;
        let configured =
            device_loss::configure(surface, &bound.frame.device, &bound.config, bounded);
        if let Err(error) = configured {
            let present = bound.present.clone();
            self.unserve(&present, &error);
        }
    }

    /// Override the color this renderer clears to every frame (#549
    /// review — see this struct's own `clear_color` field doc). `color`'s
    /// alpha is ignored (forced opaque) **unless** this renderer was
    /// constructed with `transparent: true` (`Renderer::new`, #558
    /// vibrancy review Finding 2) — in which case `color`'s own alpha is
    /// kept as given, so a caller that wants the vibrancy blur to show
    /// through an otherwise-themed clear can pass a `color` with
    /// `a < 1.0` (e.g. fully transparent, `a: 0.0`). An ordinary
    /// (non-transparent) window's clear is still never translucent, same
    /// as `native_clear_color`'s own authored literal. Public (not
    /// crate-private) because any direct consumer of this type — not just
    /// `WgpuApp`'s own windowed path — legitimately
    /// needs to keep this in sync with whatever theme it actually renders,
    /// the same way `WgpuApp` does on every
    /// `set_theme` call — including
    /// after a theme change, this renderer's own `transparent` flag (not
    /// anything the caller has to re-pass here) is what keeps the clear
    /// alpha honest on every subsequent call, not just the first one.
    ///
    /// When transparent, the stored RGB is **premultiplied** by `color`'s
    /// own alpha (see `premultiply_clear`'s own doc for why) — a caller
    /// passing a theme's opaque surface color at `a: 0.0` gets a clear of
    /// `(0,0,0,0)`, not `(theme_rgb, 0)`, which is what keeps every later
    /// `wgpu::BlendState::ALPHA_BLENDING` draw into this clear from
    /// bleeding a fraction of that theme color into otherwise-correct
    /// translucent content (#558 vibrancy review round 2, Finding 1).
    pub fn set_clear_color(&mut self, color: crate::types::Color) {
        self.kept.clear_color = Some(color);
        self.apply_kept();
    }

    /// The colour given to [`Self::set_clear_color`].
    #[cfg(all(target_os = "macos", feature = "appkit-host"))]
    pub(crate) fn clear_color(&self) -> Option<crate::types::Color> {
        self.kept.clear_color
    }

    /// Whether this renderer's surface is *really* transparent — the
    /// `effective_transparent` result `Renderer::new` actually settled
    /// on, never the raw request a caller may have asked for (#558
    /// vibrancy review round 10, Finding 1). Public, same as
    /// [`Self::set_clear_color`]: a direct consumer of this type (not
    /// just `WgpuApp`'s own windowed path) needs
    /// this to decide its own clear color — including a
    /// `WgpuApp` window itself, whose
    /// `clear_color_for_theme` must agree with this renderer's own
    /// fallback, not with whatever transparency it originally requested.
    pub fn is_transparent(&self) -> bool {
        self.kept.transparent
    }

    /// Tessellate `scene` against the supplied text system, upload the
    /// resulting triangles, issue the UI draw call and present.
    ///
    /// Returns a rendering error if the primitive stream contains an
    /// invalid offscreen layer span.
    ///
    /// A lost device is no error: the call answers
    /// [`RenderOutcome::DeviceLost`], and a later one builds everything again
    /// and draws. So does a new device that cannot serve this window, after
    /// which [`Self::redraw_at`] asks for no frame.
    pub fn render(
        &mut self,
        scene: &Scene,
        text_system: &dyn TextSystem,
    ) -> Result<RenderOutcome, MikuiError> {
        validate_layer_primitives(&scene.primitives)?;

        // A loss since the last frame: let go of the old device first, so
        // that the other windows do too before the next one is asked for.
        if self.bound.as_ref().is_some_and(Bound::is_lost) {
            self.release();
            self.application.observe(self.application.now());
            if self.application.present().is_none() {
                return Ok(self.lost());
            }
        }
        if self.bound.is_none() && !self.rebuild() {
            return Ok(self.lost());
        }
        let (Some(surface), Some(bound)) = (&self.surface, &mut self.bound) else {
            return Ok(self.lost());
        };

        let acquired = crate::frame_probe::drawable(|| surface.get_current_texture());
        let (frame, reconfigure_after_present) = match acquired {
            wgpu::CurrentSurfaceTexture::Success(frame) => (frame, false),
            wgpu::CurrentSurfaceTexture::Suboptimal(frame) => (frame, true),
            wgpu::CurrentSurfaceTexture::Timeout | wgpu::CurrentSurfaceTexture::Occluded => {
                if bound.is_lost() {
                    return Ok(self.lost_now());
                }
                crate::frame_probe::frame(false);
                return Ok(RenderOutcome::Skipped);
            }
            // A device destroyed and not yet reported only shows here.
            wgpu::CurrentSurfaceTexture::Validation => {
                if bound.present.probe() {
                    return Ok(self.lost_now());
                }
                crate::frame_probe::frame(false);
                return Ok(RenderOutcome::Skipped);
            }
            wgpu::CurrentSurfaceTexture::Outdated | wgpu::CurrentSurfaceTexture::Lost => {
                if bound.is_lost() {
                    return Ok(self.lost_now());
                }
                crate::frame_probe::frame(false);
                return Ok(RenderOutcome::NeedsReconfigure);
            }
        };

        let view = frame
            .texture
            .create_view(&wgpu::TextureViewDescriptor::default());
        let commands = bound.frame.encode(scene, text_system, &view);
        bound.frame.queue.submit([commands]);
        drop(view);
        bound.frame.queue.present(frame);
        if reconfigure_after_present && !bound.is_lost() {
            self.reconfigure();
        }
        // Lost during this very frame: it may not have reached the screen.
        if self.bound.as_ref().is_some_and(Bound::is_lost) {
            return Ok(self.lost_now());
        }
        crate::frame_probe::frame(true);
        Ok(RenderOutcome::Drawn)
    }

    /// The device was just found lost: let go of it.
    fn lost_now(&mut self) -> RenderOutcome {
        self.release();
        self.application.observe(self.application.now());
        self.lost()
    }

    fn lost(&self) -> RenderOutcome {
        crate::frame_probe::frame(false);
        RenderOutcome::DeviceLost
    }
}

/// A window's configured surface and frame on one device.
#[cfg(not(target_arch = "wasm32"))]
fn surface_frame(
    present: &Present,
    surface: &wgpu::Surface<'_>,
    kept: &Kept,
    (width, height): (u32, u32),
) -> Result<(wgpu::SurfaceConfiguration, NativeFrame), MikuiError> {
    let Present {
        adapter,
        gpu: shared,
        ..
    } = present;
    let transparent = kept.asked_transparent;
    let capabilities = surface.get_capabilities(adapter);
    let default_format = capabilities
        .formats
        .first()
        .copied()
        .ok_or_else(|| MikuiError::initialization("surface advertised no supported formats"))?;
    let format = pick_surface_format(&capabilities.formats, transparent).unwrap_or(default_format);
    let present_mode = capabilities
        .present_modes
        .iter()
        .copied()
        .find(|mode| *mode == wgpu::PresentMode::Fifo)
        .or_else(|| capabilities.present_modes.first().copied())
        .ok_or_else(|| MikuiError::initialization("surface advertised no present modes"))?;
    let backend = adapter.get_info().backend;
    let alpha_mode = pick_alpha_mode(&capabilities.alpha_modes, transparent, backend)
        .ok_or_else(|| MikuiError::initialization("surface advertised no alpha modes"))?;
    // #558 vibrancy review round 15, Finding 1 (and its own advisor-
    // caught follow-up): the mode that counts as "got real
    // transparency" is backend-dependent now, and `pick_alpha_mode`'s
    // own fallback chain can still land on a mode that *isn't* this
    // backend's real one (e.g. `PostMultiplied` off Metal, from a
    // surface advertising only that) — see `effective_transparent`'s
    // own doc for why only `transparent_alpha_mode_for(backend)`
    // counts, not any alpha-compositing mode in the abstract.
    if transparent && !effective_transparent(transparent, alpha_mode, backend) {
        eprintln!(
            "mikui-graphics: transparent renderer requested, but this {backend:?} surface \
             advertised no {:?} alpha_mode (only {:?}) — falling back to opaque, \
             so transparency (e.g. macOS vibrancy) won't be visible through rendered \
             frames",
            transparent_alpha_mode_for(backend),
            capabilities.alpha_modes
        );
    }
    // #558 vibrancy review round 10, Finding 1: shadow the raw request
    // with whether the surface actually ended up transparent — see
    // `effective_transparent`'s own doc for why `self.transparent`
    // must never be the bare request.
    let requested_transparency = transparent;
    let transparent = effective_transparent(transparent, alpha_mode, backend);

    let config = wgpu::SurfaceConfiguration {
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
        format,
        color_space: wgpu::SurfaceColorSpace::Auto,
        width,
        height,
        present_mode,
        alpha_mode,
        view_formats: vec![],
        desired_maximum_frame_latency: 2,
    };
    device_loss::configure(surface, &shared.device, &config, kept.bounded_drawables)?;

    // Preserve the legacy MSAA policy, including the per-sample shading
    // requirement for the disabled-layer compositor.
    let color_flags = adapter
        .get_texture_format_features(INTERMEDIATE_FORMAT)
        .flags;
    let supports_per_sample_shading = adapter
        .get_downlevel_capabilities()
        .flags
        .contains(wgpu::DownlevelFlags::MULTISAMPLED_SHADING);
    let sample_count = pick_sample_count(
        color_flags,
        MSAA_SAMPLE_COUNT_PREF,
        supports_per_sample_shading,
    );
    let intermediate_format = pick_intermediate_format(
        &config,
        requested_transparency,
        backend,
        sample_count,
        adapter.get_texture_format_features(OPAQUE_INTERMEDIATE_FORMAT),
    );
    eprintln!(
        "mikui-graphics: MSAA sample_count={sample_count} (preferred={MSAA_SAMPLE_COUNT_PREF}) \
         on {intermediate_format:?}"
    );

    let frame = NativeFrame::with_shared(
        shared,
        format,
        transparent,
        intermediate_format,
        sample_count,
        (width, height),
    );
    Ok((config, frame))
}

/// A window's frame over an ordinary texture, so that the `table_redraw`
/// example can time the CPU side of a draw while no window can be shown.
#[doc(hidden)]
#[cfg(native_shell)]
#[derive(Debug)]
pub struct DebugFrame {
    frame: NativeFrame,
    target: wgpu::Texture,
}

#[cfg(native_shell)]
impl DebugFrame {
    /// The format, sample count and default faces that an opaque window of
    /// `width` by `height` physical pixels takes on Metal.
    pub fn new(width: u32, height: u32) -> Result<Self, MikuiError> {
        let format = wgpu::TextureFormat::Bgra8UnormSrgb;
        let application = ApplicationRenderer::default();
        let instance = application.instance(wgpu::Instance::default);
        let present = application
            .open(application.now(), instance, None)?
            .ok_or_else(|| MikuiError::initialization("the graphics device is lost"))?;
        let (adapter, shared) = (&present.adapter, &present.gpu);
        let sample_count = pick_sample_count(
            adapter
                .get_texture_format_features(INTERMEDIATE_FORMAT)
                .flags,
            MSAA_SAMPLE_COUNT_PREF,
            adapter
                .get_downlevel_capabilities()
                .flags
                .contains(wgpu::DownlevelFlags::MULTISAMPLED_SHADING),
        );
        let config = wgpu::SurfaceConfiguration {
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
            format,
            color_space: wgpu::SurfaceColorSpace::Auto,
            width,
            height,
            present_mode: wgpu::PresentMode::Fifo,
            alpha_mode: wgpu::CompositeAlphaMode::Opaque,
            view_formats: vec![],
            desired_maximum_frame_latency: 2,
        };
        let intermediate = pick_intermediate_format(
            &config,
            false,
            adapter.get_info().backend,
            sample_count,
            adapter.get_texture_format_features(OPAQUE_INTERMEDIATE_FORMAT),
        );
        #[cfg_attr(not(feature = "slug"), allow(unused_mut))]
        let mut frame = NativeFrame::with_shared(
            shared,
            format,
            false,
            intermediate,
            sample_count,
            (width, height),
        );
        #[cfg(feature = "slug")]
        {
            let ids = crate::default_fonts::shared().1;
            frame.slug_font_id = Some(ids.regular);
            frame.slug_font_id_bold = Some(ids.bold);
            frame.slug_font_id_medium = Some(ids.medium);
        }
        let target = shared.device.create_texture(&wgpu::TextureDescriptor {
            label: Some("debug frame"),
            size: wgpu::Extent3d {
                width,
                height,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
            view_formats: &[],
        });
        Ok(Self { frame, target })
    }

    #[cfg(all(test, feature = "gpu-tests", feature = "slug"))]
    pub(crate) fn switches(&mut self) -> &mut DrawSwitches {
        &mut self.frame.switches
    }

    /// Draw `scene` with `fonts`, the faces of its own text system, and
    /// return the picture. The width must be a multiple of 64.
    #[cfg(all(test, feature = "gpu-tests", feature = "slug"))]
    pub(crate) fn picture(
        &mut self,
        scene: &Scene,
        text_system: &dyn TextSystem,
        fonts: [mikui_text::FontId; 3],
    ) -> Vec<u8> {
        let [regular, bold, medium] = fonts.map(Some);
        self.frame.slug_font_id = regular;
        self.frame.slug_font_id_bold = bold;
        self.frame.slug_font_id_medium = medium;
        let view = self
            .target
            .create_view(&wgpu::TextureViewDescriptor::default());
        let commands = self.frame.encode(scene, text_system, &view);
        let bytes_per_row = self.target.width() * 4;
        let buffer = self.frame.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("debug frame picture"),
            size: u64::from(bytes_per_row) * u64::from(self.target.height()),
            usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
            mapped_at_creation: false,
        });
        let mut copy = self
            .frame
            .device
            .create_command_encoder(&Default::default());
        copy.copy_texture_to_buffer(
            self.target.as_image_copy(),
            wgpu::TexelCopyBufferInfo {
                buffer: &buffer,
                layout: wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(bytes_per_row),
                    rows_per_image: None,
                },
            },
            self.target.size(),
        );
        self.frame.queue.submit([commands, copy.finish()]);
        buffer
            .slice(..)
            .map_async(wgpu::MapMode::Read, |result| result.expect("mapped"));
        self.frame
            .device
            .poll(wgpu::PollType::wait_indefinitely())
            .expect("the GPU finishes");
        let bytes = buffer
            .slice(..)
            .get_mapped_range()
            .expect("mapped")
            .to_vec();
        bytes
    }

    /// Draw `scene`. Returns the time that builds the commands and their
    /// buffers, the time that submits them, and the time that frees them once
    /// the GPU is done. A window pays the last one in a later frame. No wait
    /// for the GPU is in any of the three.
    pub fn draw(
        &mut self,
        scene: &Scene,
        text_system: &dyn TextSystem,
    ) -> [std::time::Duration; 3] {
        let view = self
            .target
            .create_view(&wgpu::TextureViewDescriptor::default());
        let start = std::time::Instant::now();
        let commands = self.frame.encode(scene, text_system, &view);
        let encoded = start.elapsed();
        self.frame.queue.submit([commands]);
        let submitted = start.elapsed() - encoded;
        // Long enough for the GPU to finish, so that the poll only frees.
        std::thread::sleep(std::time::Duration::from_millis(20));
        let start = std::time::Instant::now();
        let _ = self.frame.device.poll(wgpu::PollType::Poll);
        let freed = start.elapsed();
        // So that no work of this frame is left for the next one to wait on.
        let _ = self.frame.device.poll(wgpu::PollType::wait_indefinitely());
        [encoded, submitted, freed]
    }
}

#[cfg(not(target_arch = "wasm32"))]
impl NativeFrame {
    #[cfg(all(test, feature = "gpu-tests"))]
    fn new(
        device: wgpu::Device,
        queue: wgpu::Queue,
        format: wgpu::TextureFormat,
        transparent: bool,
        intermediate_format: wgpu::TextureFormat,
        sample_count: u32,
        size: (u32, u32),
    ) -> Self {
        Self::with_shared(
            &ApplicationGpu::new(device, queue),
            format,
            transparent,
            intermediate_format,
            sample_count,
            size,
        )
    }

    /// The window's part over the application's: only targets and bind groups
    /// are built here, plus the pipeline variants not yet cached.
    fn with_shared(
        shared: &ApplicationGpu,
        format: wgpu::TextureFormat,
        transparent: bool,
        intermediate_format: wgpu::TextureFormat,
        sample_count: u32,
        (width, height): (u32, u32),
    ) -> Self {
        let device = shared.device.clone();
        let queue = shared.queue.clone();
        let scene = shared.scene_pipelines(intermediate_format, sample_count);
        let (intermediate_texture, intermediate_view) =
            create_intermediate_view(&device, intermediate_format, width, height);
        let msaa_color_view =
            create_msaa_color_view(&device, intermediate_format, width, height, sample_count);
        let backdrop_blur = BackdropBlur::from_pipelines(&scene.backdrop, width, height);
        // The full scratch is allocated up front, as `BackdropBlur::new` does.
        backdrop_blur.full_scratch(&device);
        let disabled_layer =
            DisabledLayerCompositor::from_pipelines(&scene.disabled_layer, width, height);

        let present_pipeline = shared.present_pipeline(format);
        let present_bind_group_layout = shared.present_bind_group_layout.clone();
        let present_sampler = shared.present_sampler.clone();
        let present_flags_buffer =
            create_present_flags_buffer(&device, format.is_srgb(), transparent);
        let present_bind_group = create_present_bind_group(
            &device,
            &present_bind_group_layout,
            &intermediate_view,
            &present_sampler,
            &present_flags_buffer,
        );

        Self {
            device,
            queue,
            sample_count,
            ui_pipeline: scene.ui.clone(),
            clip_mask_bind_group_layout: shared.clip_mask_bind_group_layout.clone(),
            noop_clip_mask_bind_group: shared.noop_clip_mask_bind_group.clone(),
            intermediate_texture,
            intermediate_view,
            present_pipeline,
            present_bind_group_layout,
            present_sampler,
            present_flags_buffer,
            present_bind_group,
            clear_color: default_theme_clear_color(),
            transparent,
            msaa_color_view,
            backdrop_blur,
            disabled_layer,
            scrim: None,
            image_pipeline: scene.image.clone(),
            image_textures: shared.image_textures.clone(),
            image_frame: std::sync::Arc::default(),
            shadow_pipeline: scene.shadow.clone(),
            #[cfg(feature = "slug")]
            slug_adapter: scene.slug.clone(),
            #[cfg(feature = "slug")]
            slug_font_id: None,
            #[cfg(feature = "slug")]
            slug_font_id_bold: None,
            #[cfg(feature = "slug")]
            slug_font_id_medium: None,
            #[cfg(feature = "slug")]
            slug_hinting: HintingMode::None,
            #[cfg(feature = "slug")]
            text_smoothing: None,
            #[cfg(test)]
            switches: Default::default(),
            #[cfg(feature = "slug")]
            ink_boxes: Default::default(),
            #[cfg(feature = "slug")]
            slug_text_cache: shared.slug_blobs.clone(),
        }
    }

    fn resize(&mut self, width: u32, height: u32) {
        let format = self.intermediate_texture.format();
        let (intermediate_texture, intermediate_view) =
            create_intermediate_view(&self.device, format, width, height);
        self.intermediate_texture = intermediate_texture;
        self.intermediate_view = intermediate_view;
        self.msaa_color_view =
            create_msaa_color_view(&self.device, format, width, height, self.sample_count);
        self.backdrop_blur.resize(&self.device, width, height);
        self.disabled_layer.resize(&self.device, width, height);
        // The present bind group references the intermediate view by handle, so
        // it must be rebuilt whenever that view is recreated.
        self.present_bind_group = create_present_bind_group(
            &self.device,
            &self.present_bind_group_layout,
            &self.intermediate_view,
            &self.present_sampler,
            &self.present_flags_buffer,
        );
    }

    fn set_clear_color(&mut self, color: crate::types::Color) {
        let [r, g, b, a] = color.to_linear_rgba();
        let [r, g, b, a] = premultiply_clear(r, g, b, a, self.transparent);
        self.clear_color = wgpu::Color {
            r: r as f64,
            g: g as f64,
            b: b as f64,
            a: a as f64,
        };
    }

    fn encode(
        &mut self,
        scene: &Scene,
        text_system: &dyn TextSystem,
        view: &wgpu::TextureView,
    ) -> wgpu::CommandBuffer {
        let width = self.intermediate_texture.width();
        let height = self.intermediate_texture.height();
        let clear = self.clear_color;

        // Derive the ordered command stream from `Scene::primitives` and build
        // each command's GPU resources up front so they outlive the pass. The
        // renderer always consumes this stream — there is no separate
        // "all UI then all Slug" path — and lane switches happen exactly at
        // scene-order boundaries (#66). Consecutive triangle-lane commands
        // (`UiTriangles` + `BitmapText`, which share the UI pipeline) coalesce
        // into one buffer, since only same-pipeline adjacency may merge; a Slug
        // command flushes the pending triangle run first so paint order holds.
        // With the feature off every command is triangle-lane, so this collapses
        // to a single buffer + draw — byte-identical to the v0.9.3 path.
        // Triangles are projected against the logical-pixel viewport, NOT the
        // physical surface config (#97, ADR 0006 §"Viewport units").
        //
        // #171 Part B.2: when a Slug font is selected, expand every
        // component's `Primitive::Text` into Slug + (per-run/per-glyph
        // fallback) bitmap primitives *before* command classification, so
        // the ordered render path below sees the same primitive shapes it
        // already knows how to draw. With no font selected (the default) or
        // the `slug` feature off, `primitives` is exactly `scene.primitives`
        // — byte-identical to the pre-#171 bitmap-only renderer.
        // #434: `Renderer` (the native `WgpuApp` path) now carries its own
        // `slug_font_id_bold`/`slug_font_id_medium`, set via
        // `Renderer::set_slug_font_bold`/`set_slug_font_medium` — mirrors
        // `EmbeddedRenderer::render_into_timed`'s own expansion below. A
        // native `Button` label resolving `FontWeight::Medium` from
        // `WgpuTheme::button_style` now routes through the registered
        // medium face when one is selected, falling back to the regular
        // face only when it isn't (same no-op-when-absent contract as
        // before).
        //
        // Gated on *any* registered weight, not just the regular face —
        // mirrors `EmbeddedRenderer`'s own #441 review follow-up: a
        // bold/medium-only configuration (no regular face registered) must
        // still expand through Slug for the weight it does have.
        //
        // The frame's physical-pixels-per-logical-pixel ratio, derived from
        // the physical surface config vs. the logical scene viewport (#97,
        // ADR 0006) rather than threading `winit::Window::scale_factor`
        // through — both describe the same ratio, and this stays entirely
        // local to the render call. Computed fresh every frame (not cached
        // from scene-construction time), so both the Slug dilation/baseline
        // snap (#157 Phase 2/3) and the bitmap device-pixel snap (#157
        // Phase 4 variant B) self-correct on a DPI change with no separate
        // invalidation path. Sub-pixel snap/dilation only, not clip
        // placement, so staying on one shared (width-derived) scalar here
        // is fine — see `device_pixel_ratio_y`, just below, for the one
        // call site (the clip scissor's own conversion) where reusing
        // this across axes is not fine. Hoisted above `expand_slug_text`
        // (#261 follow-up scope item 4): that call needs this same value
        // for its own hinting key, computed fresh every frame exactly like
        // every other per-frame use below.
        let device_pixel_ratio = width as f32 / scene.viewport.width.max(1.0);
        // Glyph pictures drawn by this frame stay until the next one.
        self.image_textures.next_frame(&self.image_frame);
        // The clip scissor's own y-axis ratio (#374 review follow-up
        // round 3) — computed the same way as `device_pixel_ratio` above,
        // just against the height axis, rather than reusing that one. See
        // `scissor_box_from_edges`'s doc comment for why reuse drifts from where
        // content is actually drawn once `width`/`height` carry
        // independent rounding (any non-square-pixel surface, worse once
        // `clamped_physical_size` is involved).
        let device_pixel_ratio_y = height as f32 / scene.viewport.height.max(1.0);

        #[cfg(test)]
        let keep_hidden = self.switches.keep_hidden;
        #[cfg(not(test))]
        let keep_hidden = false;
        let cull = ClipCull::new([width, height], keep_hidden);

        // A text that was hidden where it stood is not even expanded.
        #[cfg(feature = "slug")]
        let mut text_cull = cull::TextCull::new(
            &mut self.ink_boxes,
            &cull,
            text_system,
            [
                self.slug_font_id,
                self.slug_font_id_bold,
                self.slug_font_id_medium,
            ],
            self.slug_hinting,
            [device_pixel_ratio, device_pixel_ratio_y],
        );

        #[cfg(feature = "slug")]
        let mut expand_all = ();
        #[cfg(feature = "slug")]
        let weighing = crate::text_smoothing::Weighing::here(self.text_smoothing);
        #[cfg(all(test, feature = "slug"))]
        let weighing = if self.switches.weigh_text {
            crate::text_smoothing::Weighing {
                setting: Some(TextSmoothing::Auto),
                system_weighs: true,
            }
        } else {
            weighing
        };
        #[cfg(feature = "slug")]
        let expanded_primitives = (self.slug_font_id.is_some()
            || self.slug_font_id_bold.is_some()
            || self.slug_font_id_medium.is_some()
            || text_system.has_system_fonts()
            || crate::slug_text::has_positioned_slug_text(&scene.primitives))
        .then(|| {
            crate::slug_text::expand_slug_text_in(
                &scene.primitives,
                self.slug_font_id,
                self.slug_font_id_bold,
                self.slug_font_id_medium,
                self.slug_hinting,
                device_pixel_ratio,
                text_system,
                &mut &*self.slug_text_cache,
                match &mut text_cull {
                    Some(cull) => cull,
                    None => &mut expand_all,
                },
                weighing,
            )
        });
        #[cfg(all(test, feature = "slug"))]
        {
            self.switches.unexpanded = text_cull.as_ref().map_or(0, |cull| cull.unexpanded);
        }
        #[cfg(feature = "slug")]
        drop(text_cull);
        #[cfg(feature = "slug")]
        let primitives: &[crate::types::Primitive] =
            expanded_primitives.as_deref().unwrap_or(&scene.primitives);
        #[cfg(not(feature = "slug"))]
        let primitives: &[crate::types::Primitive] = &scene.primitives;

        let mut encoder = self
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("mikui-graphics UI Encoder"),
            });
        let commands = build_render_commands(primitives, classify_primitive);
        let mut lane_draws: Vec<LaneDraw> = Vec::new();

        let clip_masks = FrameClipMasks::new(
            &self.device,
            &self.clip_mask_bind_group_layout,
            &self.noop_clip_mask_bind_group,
            [device_pixel_ratio, device_pixel_ratio_y],
        );
        #[cfg(test)]
        let clip_masks = FrameClipMasks {
            per_draw: self.switches.mask_per_draw,
            ..clip_masks
        };

        // Tessellate a contiguous triangle-lane primitive range into one vertex
        // buffer, tagged with the clip rect (#336) active when that range was
        // pushed — or `None` when it yields no geometry. `transform` (#267)
        // is the composed rotation/scale/opacity active when the range was
        // pushed (`transform_stack.last()`, mirroring `clip`'s own timing) —
        // applied inside `gui_vertices`, in pixel space, *after* `local_pos`/
        // `rect_size` are derived from the untransformed point (rotating the
        // point first would corrupt the rounded-corner SDF those feed).
        // `node_scale` (#267 review follow-up) also reaches the tessellator
        // itself, not just `gui_vertices` — see `tessellate_primitives_with_
        // scale`'s own doc for why a rounded `Quad`'s AA feather padding
        // needs to know it too, not just the position transform below.
        let make_triangles = |range: Range<usize>,
                              clip: ActiveClip,
                              mask: ClipMask,
                              transform: Option<crate::types::ActiveTransform>|
         -> Option<LaneDraw> {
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
            let bounds = std::iter::once(vertex_box(&vertices, [width, height]));
            if vertices.is_empty() || !cull.meets(clip, bounds) {
                return None;
            }
            let buffer = self
                .device
                .create_buffer_init(&wgpu::util::BufferInitDescriptor {
                    label: Some("mikui-graphics UI Vertices"),
                    contents: bytemuck::cast_slice(&vertices),
                    usage: wgpu::BufferUsages::VERTEX,
                });
            let mask_bind_group = clip_masks.get(&mask);
            Some(LaneDraw::Triangles {
                buffer,
                vertex_count: vertices.len() as u32,
                clip,
                mask_bind_group,
            })
        };

        // Small draws of glyphs share their buffers.
        #[cfg(feature = "slug")]
        let mut glyph_list = SlugDrawList::new(
            &self.slug_adapter,
            &self.device,
            &self.queue,
            [scene.viewport.width, scene.viewport.height],
            device_pixel_ratio,
        );

        let mut pending_triangles: Option<Range<usize>> = None;
        // #336: the active clip stack, each entry an already-physical
        // `PhysEdges` resolved at push time (see `apply_clip_primitive`'s
        // own doc for the three-rule model), narrowed by
        // `Primitive::PushClip`/`PushSelectionPass` and widened back by
        // `Primitive::PopClip` as the `Clip` lane's markers are visited
        // below — see `render_command::RenderLane::Clip`. A `Clip` command
        // never coalesces with an adjacent drawable lane (see
        // `build_render_commands`'s lane-change invariant), so every
        // primitive accumulated into `pending_triangles` between two
        // flushes was pushed under exactly the clip in effect when the run
        // opened — `clip_stack.last()` at flush time is always that same
        // value.
        let mut clip_stack: Vec<PhysEdges> = Vec::new();
        let mut clip_logical_stack: Vec<LogicalEdges> = Vec::new();
        // #511: the active rounded-clip mask stack, maintained alongside
        // `clip_stack` by `apply_clip_mask_primitive` as the `Clip` lane's
        // markers are visited below — see that function's own doc for why
        // this is a separate stack from `clip_stack` rather than folded
        // into `PhysEdges` itself.
        let mut mask_stack: Vec<ClipMask> = Vec::new();
        // #267: the active transform stack, each entry the fully-composed
        // `ActiveTransform` in effect after a `Primitive::PushTransform`
        // (see `apply_transform_primitive`/`ActiveTransform::compose_local`),
        // popped back by `Primitive::PopTransform` as the `Transform` lane's
        // markers are visited below — see `render_command::RenderLane::Transform`.
        // Same per-range timing guarantee `clip_stack` has, for the same
        // reason: a `Transform` command never coalesces with an adjacent
        // drawable lane, so every primitive accumulated into
        // `pending_triangles` between two flushes was pushed under exactly
        // the transform in effect when the run opened.
        let mut transform_stack: Vec<crate::types::ActiveTransform> = Vec::new();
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
                            width,
                            height,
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
                        apply_transform_primitive(primitive, &mut transform_stack);
                    }
                }
                RenderCommand::SlugGlyphs(_) => {
                    // Flush any open triangle run so the Slug glyphs composite
                    // over exactly the primitives that preceded them.
                    if let Some(open) = pending_triangles.take() {
                        lane_draws.extend(make_triangles(
                            open,
                            clip_stack.last().copied(),
                            mask_stack.last().cloned().unwrap_or_else(empty_clip_mask),
                            transform_stack.last().copied(),
                        ));
                    }
                    // Without the `slug` feature `classify_primitive` never
                    // emits a SlugGlyphs command, so this arm cannot run.
                    #[cfg(feature = "slug")]
                    {
                        let glyphs = scene_slug_glyphs(&primitives[range], transform_stack.last());
                        // Slug glyphs are placed in the same logical-pixel
                        // viewport as everything else (#97, ADR 0006), but
                        // dilation (#157 Phase 2 step 4) and the small-text
                        // baseline snap (#157 Phase 3) need the frame's
                        // physical-pixels-per-logical-pixel ratio, computed
                        // once above (shared with the bitmap lane's own
                        // device-pixel snap, #157 Phase 4).
                        let clip = clip_stack.last().copied();
                        let ratios = [device_pixel_ratio, device_pixel_ratio_y];
                        let boxes = glyphs
                            .iter()
                            .map(|glyph| cull::glyph_box(glyph, device_pixel_ratio, ratios));
                        if !cull.meets(clip, boxes) {
                            continue;
                        }
                        #[cfg(test)]
                        if self.switches.glyphs_per_draw {
                            let prepared = self.slug_adapter.prepare(
                                &self.device,
                                &self.queue,
                                [scene.viewport.width, scene.viewport.height],
                                device_pixel_ratio,
                                &glyphs,
                            );
                            if let Some(prepared) = prepared {
                                let mask = mask_stack.last().cloned();
                                lane_draws.push(LaneDraw::Slug(
                                    prepared,
                                    clip,
                                    clip_masks.get(&mask.unwrap_or_else(empty_clip_mask)),
                                ));
                            }
                            continue;
                        }
                        if let Some(run) = glyph_list.glyphs(&glyphs) {
                            lane_draws.push(LaneDraw::Glyphs(
                                run,
                                clip,
                                clip_masks.get(
                                    &mask_stack.last().cloned().unwrap_or_else(empty_clip_mask),
                                ),
                            ));
                        }
                    }
                }
                RenderCommand::VectorPath(_) => {
                    // Flush any open triangle run so the vector paths
                    // composite over exactly the primitives that preceded
                    // them — same invariant as the Slug glyph arm above.
                    if let Some(open) = pending_triangles.take() {
                        lane_draws.extend(make_triangles(
                            open,
                            clip_stack.last().copied(),
                            mask_stack.last().cloned().unwrap_or_else(empty_clip_mask),
                            transform_stack.last().copied(),
                        ));
                    }
                    // Without the `slug` feature `classify_primitive` never
                    // emits a VectorPath command, so this arm cannot run.
                    #[cfg(feature = "slug")]
                    {
                        let paths = scene_vector_paths(&primitives[range]);
                        let (paints, rotation) = vector_path_paints(&paths, transform_stack.last());
                        let mask = mask_stack.last().cloned().unwrap_or_else(empty_clip_mask);
                        let viewport = [scene.viewport.width, scene.viewport.height];
                        let prepared = if mask.is_empty() {
                            self.slug_adapter.prepare_vector_paints(
                                &self.device,
                                &self.queue,
                                viewport,
                                device_pixel_ratio,
                                &paints,
                                rotation,
                            )
                        } else {
                            self.slug_adapter
                                .prepare_rotated_path_paints(
                                    &self.device,
                                    &self.queue,
                                    viewport,
                                    device_pixel_ratio,
                                    &paints,
                                    rotation,
                                )
                                .into_iter()
                                .collect()
                        };
                        let mask_bind_group = clip_masks.get(&mask);
                        for draw in prepared {
                            lane_draws.push(LaneDraw::Slug(
                                draw,
                                clip_stack.last().copied(),
                                mask_bind_group.clone(),
                            ));
                        }
                    }
                }
                RenderCommand::Backdrop(_) => {
                    // Flush any open triangle run so the backdrop blur
                    // samples exactly the primitives that preceded it — same
                    // invariant as the Slug/VectorPath arms above.
                    if let Some(open) = pending_triangles.take() {
                        lane_draws.extend(make_triangles(
                            open,
                            clip_stack.last().copied(),
                            mask_stack.last().cloned().unwrap_or_else(empty_clip_mask),
                            transform_stack.last().copied(),
                        ));
                    }
                    let clip = clip_stack.last().copied();
                    let mask = mask_stack.last().cloned().unwrap_or_else(empty_clip_mask);
                    let active_transform = transform_stack.last();
                    for primitive in &primitives[range] {
                        let (backdrop, shadow, transform, coverage_scale_y) = match primitive {
                            crate::types::Primitive::Backdrop(backdrop) => {
                                (backdrop, None, None, None)
                            }
                            crate::types::Primitive::BackdropWithShadow { backdrop, shadow } => {
                                let vertices = shadow_vertices(
                                    shadow,
                                    scene.viewport.width,
                                    scene.viewport.height,
                                    device_pixel_ratio.min(device_pixel_ratio_y),
                                    active_transform,
                                );
                                let draw =
                                    shadow_vertex_buffer(&self.device, &vertices).map(|buffer| {
                                        Box::new(LaneDraw::Shadow {
                                            buffer,
                                            vertex_count: vertices.len() as u32,
                                            clip,
                                            mask_bind_group: clip_masks.get(&mask),
                                        })
                                    });
                                (
                                    backdrop,
                                    draw,
                                    active_transform.map(|t| t.affine),
                                    Some(device_pixel_ratio_y),
                                )
                            }
                            _ => unreachable!("only backdrop primitives use the backdrop lane"),
                        };
                        lane_draws.push(LaneDraw::Backdrop {
                            backdrop: *backdrop,
                            clip,
                            mask: mask.clone(),
                            shadow,
                            transform,
                            coverage_scale_y,
                        });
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
                        let crate::types::Primitive::Scrim(scrim) = primitive else {
                            continue;
                        };
                        lane_draws.push(LaneDraw::Scrim(ScrimDraw {
                            rect: transform_layer_rect(scrim.rect, transform_stack.last()),
                            color: scrim.color,
                            sigma: scrim.sigma,
                            clip: clip_stack.last().copied(),
                        }));
                    }
                }
                RenderCommand::Image(_) => {
                    // Flush any open triangle run so each image composites
                    // over exactly the primitives that preceded it — same
                    // invariant as every other non-triangle lane above.
                    if let Some(open) = pending_triangles.take() {
                        lane_draws.extend(make_triangles(
                            open,
                            clip_stack.last().copied(),
                            mask_stack.last().cloned().unwrap_or_else(empty_clip_mask),
                            transform_stack.last().copied(),
                        ));
                    }
                    for primitive in &primitives[range] {
                        let crate::types::Primitive::Image(placed) = primitive else {
                            continue;
                        };
                        let Some(bind_group) =
                            self.image_textures
                                .resolve(&self.device, &self.queue, &placed.source)
                        else {
                            // Decode failure or an unregistered host handle
                            // (see `ImageTextures::resolve`'s docs) — skip
                            // just this one primitive rather than the frame.
                            continue;
                        };
                        let buffer = image_vertex_buffer(
                            &self.device,
                            placed,
                            scene.viewport.width,
                            scene.viewport.height,
                            transform_stack.last(),
                        );
                        lane_draws.push(LaneDraw::Image {
                            buffer,
                            bind_group,
                            clip: clip_stack.last().copied(),
                            mask_bind_group: clip_masks
                                .get(&mask_stack.last().cloned().unwrap_or_else(empty_clip_mask)),
                        });
                    }
                }
                RenderCommand::Shadow(_) => {
                    // Flush any open triangle run so every shadow composites
                    // over exactly the primitives that preceded it — same
                    // invariant as every other non-triangle lane above.
                    if let Some(open) = pending_triangles.take() {
                        lane_draws.extend(make_triangles(
                            open,
                            clip_stack.last().copied(),
                            mask_stack.last().cloned().unwrap_or_else(empty_clip_mask),
                            transform_stack.last().copied(),
                        ));
                    }
                    let vertices = shadow_vertices_for_range(
                        &primitives[range.clone()],
                        scene.viewport.width,
                        scene.viewport.height,
                        device_pixel_ratio.min(device_pixel_ratio_y),
                        transform_stack.last(),
                    );
                    if let Some(buffer) = shadow_vertex_buffer(&self.device, &vertices) {
                        lane_draws.push(LaneDraw::Shadow {
                            buffer,
                            vertex_count: vertices.len() as u32,
                            clip: clip_stack.last().copied(),
                            mask_bind_group: clip_masks
                                .get(&mask_stack.last().cloned().unwrap_or_else(empty_clip_mask)),
                        });
                    }
                }
                RenderCommand::Layer(_) => {
                    // Flush any open triangle run so the layer's own
                    // children (drawn normally below, same invariant as
                    // every other non-triangle lane above) start from a
                    // clean boundary — same reasoning as `Backdrop`/`Image`/
                    // `Shadow` above. `range` usually holds exactly one
                    // marker (#533: a real `PushLayer`/`PopLayer` pair
                    // always has at least the pushed node's own Quad/Text
                    // between them, on other lanes, which breaks the
                    // coalesce) but, like adjacent `PushClip`/`PopClip`
                    // (see `classify_primitive`'s own `Clip` test), an
                    // empty span *can* coalesce into one `Layer` command
                    // covering both — the loop below handles either shape
                    // the same way, one primitive at a time.
                    if let Some(open) = pending_triangles.take() {
                        lane_draws.extend(make_triangles(
                            open,
                            clip_stack.last().copied(),
                            mask_stack.last().cloned().unwrap_or_else(empty_clip_mask),
                            transform_stack.last().copied(),
                        ));
                    }
                    for primitive in &primitives[range] {
                        match primitive {
                            crate::types::Primitive::PushLayer(marker) => {
                                // #533 review P1: see `transform_layer_rect`'s
                                // own doc for why this must consult
                                // `transform_stack`, not use `marker.rect`
                                // raw.
                                let rect =
                                    transform_layer_rect(marker.rect, transform_stack.last());
                                lane_draws.push(LaneDraw::PushLayer(
                                    rect,
                                    marker.opacity,
                                    clip_stack.last().copied(),
                                ));
                            }
                            crate::types::Primitive::PopLayer => {
                                lane_draws.push(LaneDraw::PopLayer);
                            }
                            _ => unreachable!(
                                "classify_primitive only ever routes PushLayer/PopLayer \
                                 into RenderLane::Layer"
                            ),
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

        #[cfg(feature = "slug")]
        let glyph_list = glyph_list.finish();

        // #533 review round 6 (Finding 2): drop every off-screen
        // `PushLayer`/`Backdrop` span before the dispatch loop below ever
        // sees it — see `cull_offscreen_layers_and_backdrops`'s own doc.
        let lane_draws = cull_offscreen_layers_and_backdrops(
            lane_draws,
            device_pixel_ratio,
            device_pixel_ratio_y,
            width,
            height,
        );

        {
            // UI/bitmap/Slug lanes composite in linear light. With MSAA active
            // both the attachment and the resolve target use the same format.
            // The present pass samples linear values from either storage format.
            //
            // A `Backdrop` draw (#187) is one lane that cannot share this
            // pass: it needs to *sample* `self.intermediate_view`, which a
            // still-open pass targeting that same view is simultaneously
            // writing to. A `PushLayer`/`PopLayer` span (#533) can't either,
            // for the same root reason — its own composite draw, at
            // `PopLayer`, must both sample a snapshot of `self.
            // intermediate_view` (via [`DisabledLayerCompositor::composite`])
            // and write back into it. So the triangle/Slug run is split into
            // contiguous "pass segments" at every `Backdrop`/`PushLayer`
            // boundary — each gets its own tightly block-scoped `RenderPass`
            // (so it's fully dropped, not merely emptied, before the next
            // segment's encoder work), never a single pass spanning either.
            // Only the very first segment's pass clears; every later one
            // (including the segment right after a `Backdrop`/layer span)
            // loads, so a `Backdrop`'s own `LoadOp::Load` passes and the
            // triangle pass before/after it all see the frame as one
            // continuously-composited surface, exactly as if they were one
            // pass.
            let ui_pass_target = UiPassTarget {
                intermediate_view: Some(&self.intermediate_view),
                msaa_color_view: self.msaa_color_view.as_ref(),
                clear,
            };
            let mut segment_start = 0;
            let mut cleared = false;
            let mut draw_segment = |encoder: &mut wgpu::CommandEncoder, draws: &[LaneDraw]| {
                draw_pass_segment(
                    encoder,
                    &ui_pass_target,
                    &mut cleared,
                    &self.ui_pipeline,
                    &self.image_pipeline,
                    &self.shadow_pipeline,
                    #[cfg(feature = "slug")]
                    &self.slug_adapter,
                    #[cfg(feature = "slug")]
                    Some(&glyph_list),
                    draws,
                    width,
                    height,
                );
            };
            let msaa = self.msaa_color_view.as_ref();
            let draw_target = msaa.unwrap_or(&self.intermediate_view);
            let mut i = 0;
            while i < lane_draws.len() {
                match &lane_draws[i] {
                    LaneDraw::Backdrop {
                        backdrop,
                        clip,
                        mask,
                        shadow,
                        transform,
                        coverage_scale_y,
                    } => {
                        draw_segment(&mut encoder, &lane_draws[segment_start..i]);
                        if let Some(scissor) = resolved_scissor(*clip, width, height) {
                            // The blur samples the single-sample intermediate before
                            // its underlay and composite write to the live attachment.
                            if let Some(msaa) = msaa {
                                force_msaa_resolve(&mut encoder, msaa, &self.intermediate_view);
                            }
                            self.backdrop_blur.composite(
                                &self.device,
                                &mut encoder,
                                BackdropCompositeTarget {
                                    source: &self.intermediate_view,
                                    draw_target,
                                    resolve_target: None,
                                },
                                backdrop,
                                *transform,
                                device_pixel_ratio,
                                *coverage_scale_y,
                                scissor,
                                &clip_masks.get(mask),
                                |encoder| {
                                    if let Some(shadow) = shadow.as_deref() {
                                        draw_segment(encoder, std::slice::from_ref(shadow));
                                    }
                                },
                            );
                        }
                        i += 1;
                        segment_start = i;
                    }
                    LaneDraw::PushLayer(rect, opacity, clip) => {
                        let rect = *rect;
                        let opacity = *opacity;
                        let clip = *clip;
                        draw_segment(&mut encoder, &lane_draws[segment_start..i]);
                        // Find this `PushLayer`'s own matching `PopLayer`
                        // (#533 never nests one layer span inside another,
                        // and never puts a `Backdrop` inside one either —
                        // a disabled `Button`'s own chrome has neither — so
                        // the very next `PopLayer` is always the match; a
                        // scene that violated that would panic the
                        // `expect` below rather than silently
                        // mis-composite).
                        let children_start = i + 1;
                        let children_end = lane_draws[children_start..]
                            .iter()
                            .position(|d| matches!(d, LaneDraw::PopLayer))
                            .map(|offset| children_start + offset)
                            .expect(
                                "every LaneDraw::PushLayer must have a matching \
                                 LaneDraw::PopLayer (#533: Scene::push_layer/pop_layer \
                                 are always pushed in pairs)",
                            );
                        // Render the layer's own children — ordinary
                        // `Triangles`/`Image`/`Shadow`/`Slug` draws, at
                        // their real *enabled* colors — into the scratch
                        // layer instead of `self.intermediate_view`, in one
                        // fresh pass that clears to transparent.
                        //
                        // #533 review round 5 (Finding 3): built lazily, on
                        // first actual `PushLayer` — every native renderer
                        // used to pay for these scratch textures at startup
                        // regardless of whether any widget is ever
                        // disabled. `intermediate_view` is `None` under
                        // MSAA (never built at all — see
                        // `DisabledLayerCompositor::layer_view`'s own doc):
                        // nothing reads a resolve of this layer there,
                        // `fs_composite_msaa` reads `layer_msaa_view`
                        // directly.
                        self.disabled_layer.ensure_layer_target(&self.device);
                        let layer_target = UiPassTarget {
                            intermediate_view: self.disabled_layer.layer_view(),
                            msaa_color_view: self.disabled_layer.layer_msaa_view(),
                            clear: wgpu::Color::TRANSPARENT,
                        };
                        let mut layer_cleared = false;
                        draw_pass_segment(
                            &mut encoder,
                            &layer_target,
                            &mut layer_cleared,
                            &self.ui_pipeline,
                            &self.image_pipeline,
                            &self.shadow_pipeline,
                            #[cfg(feature = "slug")]
                            &self.slug_adapter,
                            #[cfg(feature = "slug")]
                            Some(&glyph_list),
                            &lane_draws[children_start..children_end],
                            width,
                            height,
                        );
                        // Composite into the live attachment using a scissored snapshot.
                        if let Some(scissor) = layer_scissor(
                            rect,
                            clip,
                            device_pixel_ratio,
                            device_pixel_ratio_y,
                            width,
                            height,
                        ) {
                            self.disabled_layer
                                .ensure_backdrop_snapshot(&self.device, scissor);
                            self.disabled_layer.composite(
                                &self.device,
                                &mut encoder,
                                &self.intermediate_texture,
                                draw_target,
                                scissor,
                                opacity,
                            );
                        }
                        i = children_end + 1;
                        segment_start = i;
                    }
                    LaneDraw::Scrim(scrim) => {
                        draw_segment(&mut encoder, &lane_draws[segment_start..i]);
                        let dpr = [device_pixel_ratio, device_pixel_ratio_y];
                        if let Some(region) = scrim.region(dpr, (width, height)) {
                            if let Some(msaa) = msaa {
                                force_msaa_resolve(&mut encoder, msaa, &self.intermediate_view);
                            }
                            let renderer = self.scrim.get_or_insert_with(|| {
                                ScrimRenderer::new(
                                    &self.device,
                                    self.intermediate_texture.format(),
                                    self.sample_count,
                                    true,
                                )
                            });
                            renderer.prepare(&self.device, (width, height));
                            renderer.draw(
                                &self.device,
                                &mut encoder,
                                &self.intermediate_view,
                                draw_target,
                                region,
                                dpr.map(|ratio| scrim.sigma * ratio),
                                scrim.color,
                            );
                        }
                        i += 1;
                        segment_start = i;
                    }
                    LaneDraw::PopLayer => {
                        unreachable!(
                            "every LaneDraw::PopLayer is consumed by its own PushLayer's \
                             handler above, never visited on its own"
                        )
                    }
                    _ => i += 1,
                }
            }
            draw_segment(&mut encoder, &lane_draws[segment_start..]);
            if let Some(msaa) = msaa {
                force_msaa_resolve(&mut encoder, msaa, &self.intermediate_view);
            }
        }

        // Present pass: encode the linear intermediate to the surface. A single
        // full-screen triangle samples the intermediate and (when the surface
        // is UNORM) applies the linear→sRGB OETF; an sRGB surface encodes on
        // write instead. The triangle covers every pixel, so the clear is only
        // to keep the freshly-acquired surface texture defined for validation.
        // See `present.wgsl` + ADR 0006 §"Color space + blending".
        {
            let mut present = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("mikui-graphics Present Pass"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view,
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
            present.set_pipeline(&self.present_pipeline);
            present.set_bind_group(0, &self.present_bind_group, &[]);
            present.draw(0..3, 0..1);
        }

        #[cfg(test)]
        {
            self.switches.skipped = cull.skipped();
            self.switches.masks = clip_masks.count.get();
        }

        encoder.finish()
    }
}

/// Resolve the live attachment before a pass samples the single-sample intermediate.
#[cfg(not(target_arch = "wasm32"))]
fn force_msaa_resolve(
    encoder: &mut wgpu::CommandEncoder,
    msaa_view: &wgpu::TextureView,
    resolve_view: &wgpu::TextureView,
) {
    encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
        label: Some("mikui-graphics MSAA Resolve"),
        color_attachments: &[Some(wgpu::RenderPassColorAttachment {
            view: msaa_view,
            depth_slice: None,
            resolve_target: Some(resolve_view),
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

/// Draw one contiguous run of `draws` (never containing a `LaneDraw::Backdrop`
/// — callers split the full `lane_draws` list at every `Backdrop` boundary
/// before calling this, see [`Renderer::render`]) inside its own tightly
/// block-scoped render pass against `intermediate_view`. `*cleared` tracks
/// whether *any* earlier segment this frame has already cleared the target;
/// every segment after the first one loads instead, so a `Backdrop`'s own
/// `LoadOp::Load` passes and the triangle segments before/after it all
/// composite onto one continuously-built frame, exactly as if they were a
/// single pass. The first segment clears even when it is empty, so a
/// backdrop or layer at the start of the frame sees the cleared target.
/// The intermediate's view + optional MSAA attachment + the frame's clear
/// color, bundled so [`draw_pass_segment`] stays under clippy's argument-count
/// lint.
#[cfg(not(target_arch = "wasm32"))]
struct UiPassTarget<'a> {
    /// `None` only for the disabled layer's own children pass under MSAA
    /// (#533 review round 5, Finding 3) — `fs_composite_msaa` reads
    /// `msaa_color_view` directly now (round 4), never a resolve of it, so
    /// resolving into a `layer_view` nothing reads was pure waste. Every
    /// other caller passes `Some` — there is no live MSAA attachment to
    /// fall back on otherwise.
    intermediate_view: Option<&'a wgpu::TextureView>,
    msaa_color_view: Option<&'a wgpu::TextureView>,
    clear: wgpu::Color,
}

#[cfg(not(target_arch = "wasm32"))]
#[allow(clippy::too_many_arguments)] // `image_pipeline` (#196) and `shadow_pipeline` (#481 round 8) join the existing load-bearing lane pipelines; see this function's own clippy escape hatch note above.
fn draw_pass_segment(
    encoder: &mut wgpu::CommandEncoder,
    target: &UiPassTarget<'_>,
    cleared: &mut bool,
    ui_pipeline: &wgpu::RenderPipeline,
    image_pipeline: &wgpu::RenderPipeline,
    shadow_pipeline: &wgpu::RenderPipeline,
    #[cfg(feature = "slug")] slug_adapter: &SlugAdapter,
    // What the `Glyphs` draws are in.
    #[cfg(feature = "slug")] glyph_list: Option<&PreparedSlugList<'_>>,
    draws: &[LaneDraw],
    target_width: u32,
    target_height: u32,
) {
    // #533 review round 6 same-class check: an empty segment between two
    // adjacent `Backdrop`/`PushLayer` boundaries (e.g. two disabled
    // buttons right next to each other, nothing else drawn between them)
    // used to still open a full render pass here — a Load/Store with no
    // draws in it, plus (under MSAA) a real resolve-on-store against the
    // live attachment — purely to do nothing. Only safe to skip once
    // something has *already* cleared this target this frame (`*cleared`):
    // the very first segment still must run even with zero draws, because
    // that pass is what performs the clear.
    if draws.is_empty() && *cleared {
        return;
    }
    let load = if *cleared {
        wgpu::LoadOp::Load
    } else {
        wgpu::LoadOp::Clear(target.clear)
    };
    let color_attachment = match target.msaa_color_view {
        // A resolve covers the entire attachment. Defer it to the passes
        // that sample the intermediate, even when segments split for layers.
        Some(msaa) => wgpu::RenderPassColorAttachment {
            view: msaa,
            depth_slice: None,
            resolve_target: None,
            ops: wgpu::Operations {
                load,
                store: wgpu::StoreOp::Store,
            },
        },
        None => wgpu::RenderPassColorAttachment {
            view: target.intermediate_view.expect(
                "UiPassTarget::intermediate_view must be Some when there is no live MSAA \
                 attachment to render into directly",
            ),
            depth_slice: None,
            resolve_target: None,
            ops: wgpu::Operations {
                load,
                store: wgpu::StoreOp::Store,
            },
        },
    };
    let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
        label: Some("mikui-graphics UI Pass"),
        color_attachments: &[Some(color_attachment)],
        depth_stencil_attachment: None,
        timestamp_writes: None,
        occlusion_query_set: None,
        multiview_mask: None,
    });
    for draw in draws {
        let Some(clip) = draw.draw_clip() else {
            // Scene validation and lane splitting keep boundaries out of these
            // segments. If one slips through, skip it before setting a scissor.
            continue;
        };
        // #336: every draw sets its own scissor rect explicitly, even back
        // to the full target for an unclipped one — `set_scissor_rect`
        // state persists across draws *within* this one pass, so a clipped
        // draw's scissor would otherwise leak onto the next, unrelated one.
        let Some((x, y, width, height)) = resolved_scissor(clip, target_width, target_height)
        else {
            // The clip narrowed to nothing (#336) — skip this draw rather
            // than asking `wgpu` for a zero-size scissor rect.
            continue;
        };
        pass.set_scissor_rect(x, y, width, height);
        match draw {
            LaneDraw::Triangles {
                buffer,
                vertex_count,
                mask_bind_group,
                ..
            } => {
                pass.set_pipeline(ui_pipeline);
                pass.set_bind_group(0, mask_bind_group, &[]);
                pass.set_vertex_buffer(0, buffer.slice(..));
                pass.draw(0..*vertex_count, 0..1);
            }
            #[cfg(feature = "slug")]
            LaneDraw::Glyphs(run, _, mask_bind_group) => {
                if let Some(list) = glyph_list {
                    list.draw_clipped(&mut pass, run, mask_bind_group);
                }
            }
            #[cfg(feature = "slug")]
            LaneDraw::Slug(prepared, _, mask_bind_group) => {
                slug_adapter.draw_clipped(&mut pass, prepared, mask_bind_group);
            }
            LaneDraw::Backdrop { .. }
            | LaneDraw::PushLayer(_, _, _)
            | LaneDraw::PopLayer
            | LaneDraw::Scrim(_) => {}
            LaneDraw::Image {
                buffer,
                bind_group,
                mask_bind_group,
                ..
            } => {
                pass.set_pipeline(image_pipeline);
                pass.set_bind_group(0, bind_group, &[]);
                pass.set_bind_group(1, mask_bind_group, &[]);
                pass.set_vertex_buffer(0, buffer.slice(..));
                pass.draw(0..6, 0..1);
            }
            LaneDraw::Shadow {
                buffer,
                vertex_count,
                mask_bind_group,
                ..
            } => {
                pass.set_pipeline(shadow_pipeline);
                pass.set_bind_group(0, mask_bind_group, &[]);
                pass.set_vertex_buffer(0, buffer.slice(..));
                pass.draw(0..*vertex_count, 0..1);
            }
        }
    }
    *cleared = true;
}

/// `(v * dpr - 0.5).ceil()` — the pixel-center snap Rule 2 (#504 sixth
/// follow-up review, fourth round) requires for a `TextField` selection's
/// logical edges: physical pixel `i` is selected iff its center `i + 0.5`
/// falls inside `[start_logical * dpr, end_logical * dpr)`. Deliberately
/// not `f32::round` (round-half-away-from-zero) — the two diverge exactly
/// at `x.5` physical boundaries, which happen on *every* odd-integer
/// logical coordinate at a `.5`-fractional DPR (1.5x, 2.5x — both real,
/// not hypothetical): e.g. `23 * 1.5 = 34.5`: `round` gives `35`,
/// `ceil(34.5 - 0.5) = ceil(34.0) = 34` is correct — physical pixel 34's
/// own center, `34.5`, is not `< 34.5`, so it must *not* be selected, but
/// `round`'s `35` would wrongly include it as the far edge. Applied to
/// all four of a selection's logical edges via [`snap_highlight`], so
/// every one of its five passes ([`crate::types::SelectionPass`]) derives
/// the exact same four snapped integers from the exact same four inputs
/// — there is no separate "which mode wins a tie" question, because
/// there is no tie to resolve.
pub(crate) fn snap_to_pixel_center(v: f32, dpr: f32) -> f32 {
    (v * dpr - 0.5).ceil()
}

/// Round already-narrowed [`LogicalEdges`] to physical pixels — floor the
/// near edge, ceil the far edge, so a clip never shaves a whole device
/// pixel off content that is genuinely unclipped (Rule 1, #504 sixth
/// follow-up review, fourth round). Takes `edges` rather than a `Rect`
/// deliberately (fifth round): the caller must have already intersected
/// against the ancestor's own *logical* edges and confirmed the result
/// is non-empty ([`LogicalEdges::is_empty`]) before calling this —
/// rounding a clip's own raw edges independently, *before* that logical
/// check, is exactly what let two genuinely disjoint (or merely
/// touching) clips round toward each other into a spurious non-empty
/// overlap (see [`LogicalEdges`]'s own doc for the named repro). Once the
/// input is known non-empty, rounding monotonically preserves
/// containment: `floor`/`ceil` are both order-preserving, so if `L ⊆
/// ancestor_logical` then `outward_round_edges(L) ⊆ outward_round_edges(
/// ancestor_logical)` always holds too — this is what makes a final
/// intersection against the ancestor's own physical box
/// ([`apply_clip_primitive`]) a pure defensive no-op rather than a
/// load-bearing correction.
fn outward_round_edges(edges: LogicalEdges, dpr_x: f32, dpr_y: f32) -> PhysEdges {
    PhysEdges {
        x0: (edges.x0 * dpr_x).floor(),
        y0: (edges.y0 * dpr_y).floor(),
        x1: (edges.x1 * dpr_x).ceil(),
        y1: (edges.y1 * dpr_y).ceil(),
    }
}

/// Convenience for a plain top-level `Rect` with no ancestor to narrow
/// against (used by the `#[cfg(test)]` [`scissor_rect_px`] wrapper below,
/// whose fixtures are already top-level rects) — checks `rect`'s own
/// logical area before rounding (a genuinely empty input, zero width or
/// height, must stay empty regardless of where its degenerate edge lands
/// on the physical pixel grid), then delegates to
/// [`outward_round_edges`]. Real dispatch paths go through
/// [`apply_clip_primitive`] instead, which narrows against a real
/// ancestor's *logical* edges first ([`LogicalEdges`]) rather than
/// assuming "no ancestor" the way this convenience does.
#[cfg(test)]
fn outward_box(rect: Rect, dpr_x: f32, dpr_y: f32) -> PhysEdges {
    let edges = LogicalEdges::from_rect(rect);
    if edges.is_empty() {
        return PhysEdges::EMPTY;
    }
    outward_round_edges(edges, dpr_x, dpr_y)
}

/// Rule 2: snap a `TextField` selection's four logical edges to physical
/// pixels once, via [`snap_to_pixel_center`] — returns `(sL, sR, sT,
/// sB)`. Every one of the five [`crate::types::SelectionPass`] variants
/// ([`selection_pass_box`]) derives its own box from these same four
/// numbers, so passes can never disagree with each other (or with the
/// highlight's own background fill, drawn from the same `highlight` rect
/// under the `Selected` pass's scissor) about where the selection
/// actually starts or ends.
fn snap_highlight(highlight: Rect, dpr_x: f32, dpr_y: f32) -> (f32, f32, f32, f32) {
    (
        snap_to_pixel_center(highlight.origin.x, dpr_x),
        snap_to_pixel_center(highlight.width_end(), dpr_x),
        snap_to_pixel_center(highlight.origin.y, dpr_y),
        snap_to_pixel_center(highlight.height_end(), dpr_y),
    )
}

/// Rule 3: one selection pass's own physical box, narrowed against
/// `ancestor` — built directly from `ancestor`'s own already-resolved
/// edges and the shared `(sL, sR, sT, sB)` [`snap_highlight`] computed,
/// so no pass needs to coordinate with its siblings beyond sharing those
/// same four numbers: `PlainLeft`/`PlainRight` span the ancestor's full
/// height outside the snapped x-range, `Top`/`Bottom` span the snapped
/// x-range outside the snapped y-range, and `Selected` is exactly the
/// snapped box — by construction these five intervals are pairwise
/// disjoint and their union is exactly `ancestor`, with no overlap, no
/// gap, and no tie to break.
fn selection_pass_box(
    pass: crate::types::SelectionPass,
    ancestor: PhysEdges,
    (sl, sr, st, sb): (f32, f32, f32, f32),
) -> PhysEdges {
    use crate::types::SelectionPass;
    let own = match pass {
        SelectionPass::PlainLeft => PhysEdges { x1: sl, ..ancestor },
        SelectionPass::PlainRight => PhysEdges { x0: sr, ..ancestor },
        SelectionPass::Top => PhysEdges {
            x0: sl,
            x1: sr,
            y1: st,
            ..ancestor
        },
        SelectionPass::Bottom => PhysEdges {
            x0: sl,
            x1: sr,
            y0: sb,
            ..ancestor
        },
        SelectionPass::Selected => PhysEdges {
            x0: sl,
            x1: sr,
            y0: st,
            y1: sb,
        },
    };
    ancestor.intersect(own)
}

/// Convert a scene-space clip rect (#336, logical px, same space as every
/// other scene geometry — ADR 0006 §"Viewport units contract") to a
/// physical-pixel GPU scissor box, clamped to the color target's own
/// bounds, via [`outward_box`] — the only rounding a top-level `Rect`
/// clip gets (Rule 1). `None` (no active clip) scissors to the full
/// target, matching `wgpu`'s own default.
///
/// Test-only (#504 sixth follow-up review, fourth round): every real
/// dispatch path narrows and converts a clip through
/// [`apply_clip_primitive`] now, which (unlike this function) can narrow
/// against a real ancestor. Kept as a convenience wrapper for the
/// existing test suite's fixtures, which are already plain top-level
/// `Rect`s with no ancestor to narrow against.
#[cfg(test)]
pub(crate) fn scissor_rect_px(
    clip: Option<Rect>,
    device_pixel_ratio_x: f32,
    device_pixel_ratio_y: f32,
    target_width: u32,
    target_height: u32,
) -> Option<ClipBox> {
    let Some(rect) = clip else {
        return Some((0, 0, target_width, target_height));
    };
    PhysEdges::full_target(target_width, target_height)
        .intersect(outward_box(
            rect,
            device_pixel_ratio_x,
            device_pixel_ratio_y,
        ))
        .to_clip_box()
}

/// Apply one `Clip`-lane primitive to `clip_stack`/`clip_logical_stack`
/// (kept in lockstep — every push pushes to both, every pop pops both, so
/// `clip_logical_stack.last()` always corresponds to `clip_stack.last()`'s
/// own ancestor context), shared by every real dispatch that walks one
/// (the windowed [`Renderer`]'s own loop,
/// [`embedded::EmbeddedRenderer::render_into`], and
/// [`capture::draw_images`]'s separate image-only replay) — so the three
/// rules below can only be wrong in one place, not silently diverge
/// between dispatch paths.
///
/// #511: `Primitive::PushClipRounded` shares `PushClip`'s own rule
/// (Rule 1) exactly, its `CornerRadii` payload ignored by this function —
/// that payload instead feeds a *separate* mask stack
/// ([`apply_clip_mask_primitive`]) real dispatch call sites maintain
/// alongside this one. Splitting the two means every existing `PushClip`/
/// `PushSelectionPass`/`PopClip` test and call site here (and the many
/// direct, `apply_clip_primitive`-only unit tests below) stays exactly as
/// it was — this function's own contract (a plain rectangular scissor
/// stack) is unchanged by #511, not extended in place.
///
/// #504 sixth follow-up review, fourth round: replaces the previous two
/// rounds' single shared tie-breaking rule (an ancestor-vs-child edge
/// comparison applied uniformly to *every* pair of clips) with three
/// separate rules and no tie logic anywhere — the previous approach
/// conflated two relationships that are not the same and must not share
/// one mechanism:
///
/// - **Containment** (a `TextField`/`ScrollArea` nested inside another
///   `ScrollArea`'s clip): [`crate::types::Primitive::PushClip`] first
///   intersects its own *logical* edges against its ancestor's own
///   accumulated logical edges ([`LogicalEdges::intersect`], fifth
///   round — see that type's own doc for why this has to happen *before*
///   any rounding), and only if that's non-empty rounds the result once
///   via [`outward_round_edges`] and intersects it with the ancestor's
///   own already-physical box ([`PhysEdges::intersect`] — plain
///   `f32::max`/`f32::min`, a defensive no-op given rounding's
///   monotonicity, never a load-bearing correction). `child ⊆ ancestor`
///   holds by construction, and a logically empty intersection stays
///   empty, full stop — no special case for a tie, no rounding ever
///   applied to a pair that was already disjoint before rounding.
/// - **Selection snapping** ([`snap_highlight`], Rule 2): a `TextField`'s
///   highlight's four logical edges snap to physical pixels exactly
///   once, via the pixel-center rule — not `outward_box`'s floor/ceil,
///   which is what let the previous round's selected pass disagree with
///   its own highlight's actual pixel-center boundary.
/// - **Passes** ([`selection_pass_box`], Rule 3): each of a `TextField`'s
///   five [`crate::types::Primitive::PushSelectionPass`] passes builds
///   its own box directly from the ancestor's own resolved edges and the
///   shared snapped boundaries — disjoint and ancestor-covering by
///   interval construction, not by comparing roundings. Unlike
///   `PushClip`, a selection pass's own *logical* state is simply
///   inherited from its ancestor unchanged (not narrowed to the pass's
///   own slice): nothing here independently rounds two possibly-disjoint
///   logical rects the way two sibling `PushClip`s can (one side of
///   every pass's own box is always the ancestor's *already-resolved*
///   physical edge, copied verbatim, never re-rounded), so this
///   construction cannot reproduce Rule 1's bug regardless of which
///   logical state a future nested push would narrow against. Narrowing
///   a pass's own slice to a tighter logical state is deliberately
///   *not* done: it would make a hypothetical `PushClip` nested directly
///   under `PlainLeft` drop the fringe pixel Rule 3 intends to paint
///   plain (the pixel between the ancestor's own rounding and the
///   selection's snapped boundary) — confirmed unreachable today
///   (nothing in this crate nests a plain clip inside a selection pass),
///   same scoping precedent as the fourth round's own containment gap.
///
/// A push that narrows to nothing needs no canonical "empty" sentinel
/// beyond [`PhysEdges::EMPTY`]: [`PhysEdges::intersect`] on an already-
/// degenerate box and any other box stays degenerate (if `x1 <= x0` then
/// `min(x1, other.x1) <= x1 <= x0 <= max(x0, other.x0)`, so the new
/// `x1' <= x0'` too), so emptiness propagates through further nested
/// pushes for free. This is still a distinct state from `clip_stack`
/// being empty (nothing ever pushed, meaning "unclipped, draw the full
/// target") — seen *through* [`ActiveClip`]'s `Option` layer, not
/// collapsed into it, since the stack's own length (not its top entry's
/// value) is what tells those two states apart. `PopClip` stays balanced
/// either way.
#[allow(clippy::too_many_arguments)] // every argument is load-bearing, borrowed caller state — same escape hatch `draw_images` and `EmbeddedRenderer::render_into` already use.
pub(crate) fn apply_clip_primitive(
    primitive: &crate::types::Primitive,
    clip_stack: &mut Vec<PhysEdges>,
    clip_logical_stack: &mut Vec<LogicalEdges>,
    device_pixel_ratio_x: f32,
    device_pixel_ratio_y: f32,
    target_width: u32,
    target_height: u32,
    transform: Option<&crate::types::ActiveTransform>,
) {
    let ancestor_physical = || {
        clip_stack
            .last()
            .copied()
            .unwrap_or_else(|| PhysEdges::full_target(target_width, target_height))
    };
    let ancestor_logical = || {
        clip_logical_stack
            .last()
            .copied()
            .unwrap_or(LogicalEdges::UNBOUNDED)
    };
    match primitive {
        // #511: `PushClipRounded`'s rectangular containment narrows
        // `clip_stack`/`clip_logical_stack` exactly like `PushClip` —
        // same `Rect`-intersection rule, `radii` ignored here (the
        // rounded mask those carry is a *separate* stack
        // [`apply_clip_mask_primitive`] maintains alongside this one; see
        // its own doc for why the two are split rather than folded into
        // one function).
        crate::types::Primitive::PushClip(rect)
        | crate::types::Primitive::PushClipRounded(rect, _) => {
            let rect = transform_clip_rect(*rect, transform);
            let narrowed_logical = ancestor_logical().intersect(LogicalEdges::from_rect(rect));
            let physical = if narrowed_logical.is_empty() {
                PhysEdges::EMPTY
            } else {
                outward_round_edges(narrowed_logical, device_pixel_ratio_x, device_pixel_ratio_y)
                    .intersect(ancestor_physical())
            };
            clip_stack.push(physical);
            clip_logical_stack.push(narrowed_logical);
        }
        crate::types::Primitive::PushSelectionPass(highlight, pass) => {
            let highlight = transform_clip_rect(*highlight, transform);
            let snapped = snap_highlight(highlight, device_pixel_ratio_x, device_pixel_ratio_y);
            clip_stack.push(selection_pass_box(*pass, ancestor_physical(), snapped));
            clip_logical_stack.push(ancestor_logical());
        }
        crate::types::Primitive::PopClip => {
            clip_stack.pop();
            clip_logical_stack.pop();
        }
        _ => unreachable!(
            "classify_primitive routes only PushClip/PushSelectionPass/PushClipRounded/PopClip \
             to RenderLane::Clip"
        ),
    }
}

/// Resolve a clip at its push, before descendants introduce more transforms.
/// GPU scissors use the axis-aligned bounding box under rotation (#267).
pub(crate) fn transform_clip_rect(
    rect: Rect,
    transform: Option<&crate::types::ActiveTransform>,
) -> Rect {
    transform.map_or(rect, |t| t.affine.transform_rect_bounds(rect))
}

pub(crate) fn transform_clip_radii(
    radii: CornerRadii,
    transform: Option<&crate::types::ActiveTransform>,
) -> CornerRadii {
    let scale = transform.map_or(1.0, |t| t.affine.a.hypot(t.affine.b));
    CornerRadii {
        top_left: radii.top_left * scale,
        top_right: radii.top_right * scale,
        bottom_right: radii.bottom_right * scale,
        bottom_left: radii.bottom_left * scale,
    }
}

/// Update `transform_stack` from one `Primitive::PushTransform`/
/// `Primitive::PopTransform` marker (#267) — the `Transform`-lane
/// counterpart to [`apply_clip_primitive`]. A push composes the node's own
/// local rotation/scale/opacity with whatever transform is already active
/// (`transform_stack.last()`, or identity if the stack is empty), so
/// nested scopes cascade — see [`crate::types::ActiveTransform::compose_local`].
pub(crate) fn apply_transform_primitive(
    primitive: &crate::types::Primitive,
    transform_stack: &mut Vec<crate::types::ActiveTransform>,
) {
    match primitive {
        crate::types::Primitive::PushTransform(local) => {
            let active = transform_stack
                .last()
                .copied()
                .unwrap_or(crate::types::ActiveTransform::IDENTITY)
                .compose_local(*local);
            transform_stack.push(active);
        }
        crate::types::Primitive::PopTransform => {
            transform_stack.pop();
        }
        _ => unreachable!(
            "classify_primitive routes only PushTransform/PopTransform to RenderLane::Transform"
        ),
    }
}

/// The scissor to draw `clip` with, or `None` to skip the draw entirely
/// (#336: `wgpu` rejects a zero-size scissor rect, so a clip narrowed to
/// nothing must skip the draw rather than ask for one). `clip` carries
/// already-physical [`PhysEdges`] resolved at push time (see
/// [`apply_clip_primitive`]) — no device-pixel ratio needed here anymore,
/// just the final empty-check + `u32` cast ([`PhysEdges::to_clip_box`]).
pub(crate) fn resolved_scissor(
    clip: ActiveClip,
    target_width: u32,
    target_height: u32,
) -> Option<ClipBox> {
    match clip {
        Some(edges) => edges.to_clip_box(),
        None => Some((0, 0, target_width, target_height)),
    }
}

/// [`resolved_scissor`], further intersected with `rect` (#533) — used only
/// for a [`LaneDraw::PushLayer`] span's own composite draw, which (unlike
/// `Backdrop`'s own rounded-rect composite geometry) is a plain fullscreen
/// triangle with no shape of its own to stay within: the layer's per-pixel
/// alpha already makes the composite a no-op everywhere outside the
/// widget's real footprint (see `disabled_layer_1x.wgsl`/
/// `disabled_layer_msaa.wgsl`'s own docs, and
/// `disabled_layer::tests::gpu::composite_is_a_no_op_where_the_layer_is_fully_transparent`),
/// so skipping this intersection would still be *correct*, just wasteful —
/// recomputing the whole viewport's worth of pixels for every disabled
/// widget instead of only its own rect.
///
/// `rect` is logical-pixel scene space like every other geometry value
/// here (ADR 0006 §"Viewport units contract"), so it's rounded to physical
/// pixels the same way [`apply_clip_primitive`] rounds a `Primitive::
/// PushClip`'s rect — [`outward_round_edges`] (floor the near edges, ceil
/// the far ones), never a plain cast, which would independently truncate
/// `x0` and `x1 - x0` and could silently shrink the box by a whole pixel
/// (#533 review: at `x0 = 10.7, x1 = 50.3` a plain cast gives `x = 10,
/// width = 39`, cutting column 49 — exactly where a disabled border's own
/// right edge can land). Padded one further physical pixel on every side
/// beyond that: `quad_color`'s own rounded-rect/AA coverage can still give
/// a pixel just outside the mathematical rect edge a nonzero fractional
/// coverage, and over-scissoring here is free (same no-op property above).
///
/// `#[cfg(not(wasm32))]`, unlike [`resolved_scissor`]/[`apply_clip_primitive`]
/// above (both shared with [`embedded::EmbeddedRenderer`]): this helper has
/// exactly one caller, [`Renderer::render`]'s own `LaneDraw::PushLayer`
/// arm, which only exists on the same native-only `impl Renderer` block
/// this module gates out for wasm32 — an ungated copy would just be dead
/// code there, which `cargo clippy --target wasm32-unknown-unknown -- -D
/// warnings` (CI's own wasm32 lane) treats as a hard failure.
/// A [`Primitive::PushLayer`] marker's own `rect`, mapped into the space
/// its child geometry actually renders in (#533 review P1) — the
/// layer scissor follows the same transform as a pushed clip.
///
/// `marker.rect` is always recorded in the pushing node's own
/// untransformed logical space — scene construction never bakes an
/// ancestor `PushTransform` into it, the same convention every other
/// `Primitive`'s own geometry follows (#267). But the layer's *children*
/// (every `Triangles`/`Image`/`Shadow` draw between this marker and its
/// matching `PopLayer`) tessellate against whatever `transform` is active
/// when they're walked, same as any other primitive. Compositing the
/// finished layer back using the raw, untransformed `rect` as its own
/// scissor would therefore clip a scaled-up or rotated disabled widget
/// back down to its pre-transform footprint — exactly the #533 review's
/// reported bug. `None` (no active transform) returns `rect` unchanged;
/// `Some` applies [`Affine2::transform_rect_bounds`] — exact under a pure
/// scale, the documented axis-aligned-bounding-box fallback under
/// rotation (a GPU scissor can never itself be rotated).
fn transform_layer_rect(rect: Rect, transform: Option<&crate::types::ActiveTransform>) -> Rect {
    transform_clip_rect(rect, transform)
}

/// Enforces flat, balanced, backdrop-free layer spans as documented by
/// [`crate::types::DisabledLayerMarker`]. Both backdrop variants require
/// their own composite pass and cannot be drawn into the layer's scratch
/// target. [`Renderer::render`] validates before acquiring a surface frame.
pub(crate) fn validate_layer_primitives(
    primitives: &[crate::types::Primitive],
) -> Result<(), MikuiError> {
    use crate::types::Primitive;
    let mut open_at: Option<usize> = None;
    for (index, primitive) in primitives.iter().enumerate() {
        match primitive {
            Primitive::PushLayer(_) => {
                if let Some(outer) = open_at {
                    return Err(MikuiError::rendering(format!(
                        "scene primitive {index}: PushLayer opened while another \
                         PushLayer (primitive {outer}) was still open — \
                         PushLayer/PopLayer spans must be flat, never nested"
                    )));
                }
                open_at = Some(index);
            }
            Primitive::PopLayer => {
                if open_at.take().is_none() {
                    return Err(MikuiError::rendering(format!(
                        "scene primitive {index}: PopLayer with no matching \
                         PushLayer currently open"
                    )));
                }
            }
            Primitive::Backdrop(_) | Primitive::BackdropWithShadow { .. } | Primitive::Scrim(_) => {
                if let Some(outer) = open_at {
                    return Err(MikuiError::rendering(format!(
                        "scene primitive {index}: backdrop effect drawn inside an open \
                         PushLayer span (primitive {outer}) — PushLayer/PopLayer \
                         spans must be backdrop-free"
                    )));
                }
            }
            _ => {}
        }
    }
    if let Some(outer) = open_at {
        return Err(MikuiError::rendering(format!(
            "scene primitive {outer}: PushLayer has no matching PopLayer"
        )));
    }
    Ok(())
}

fn layer_scissor(
    rect: Rect,
    clip: ActiveClip,
    device_pixel_ratio_x: f32,
    device_pixel_ratio_y: f32,
    target_width: u32,
    target_height: u32,
) -> Option<ClipBox> {
    let rounded = outward_round_edges(
        LogicalEdges::from_rect(rect),
        device_pixel_ratio_x,
        device_pixel_ratio_y,
    );
    let padded = PhysEdges {
        x0: rounded.x0 - 1.0,
        y0: rounded.y0 - 1.0,
        x1: rounded.x1 + 1.0,
        y1: rounded.y1 + 1.0,
    };
    let ancestor = clip.unwrap_or_else(|| PhysEdges::full_target(target_width, target_height));
    padded.intersect(ancestor).to_clip_box()
}

/// Drop every `LaneDraw::PushLayer..=PopLayer` span (the markers *and*
/// everything between them) whose own [`layer_scissor`] is already empty,
/// and every `LaneDraw::Backdrop` whose own [`resolved_scissor`] is already
/// empty — run once, before [`Renderer::render`]'s own dispatch loop ever
/// sees `lane_draws` (#533 review round 6, Finding 2).
///
/// Before this ran, a fully off-screen disabled widget (e.g. inside a
/// `ScrollArea`, scrolled out of view) still cost a full round trip through
/// the dispatch loop's `PushLayer` arm: flush the main segment, lazily
/// allocate-or-reuse the compositor's scratch texture, clear it, render the
/// layer's children into it, snapshot the backdrop, and composite — all of
/// it discarded the instant the composite's own scissor rect (computed
/// *after* all of that) turned out to be empty. A scroll area full of such
/// buttons repeated the whole cost once per button, every frame. Culling
/// the span here, before any of that machinery runs, means an off-screen
/// disabled widget costs nothing at all: [`DisabledLayerCompositor::ensure_layer_target`]/
/// [`DisabledLayerCompositor::ensure_backdrop_snapshot`] are never even
/// called for it (so a `ScrollArea` where *every* disabled button starts
/// off-screen never allocates the compositor's scratch textures at all —
/// this composes with #533 review round 5's own lazy-allocation fix rather
/// than duplicating it).
///
/// Uses the *exact* [`layer_scissor`]/[`resolved_scissor`] call, with the
/// *exact* arguments, the dispatch loop's own `PushLayer`/`Backdrop` arms
/// use for their own composite draws — so this cull decision and that
/// composite decision can never disagree: a span this function keeps is
/// always one the dispatch loop goes on to actually composite, and a span
/// it drops is always one the dispatch loop would have skipped compositing
/// anyway. Both arms keep their own `if let Some(scissor) = ...` check
/// after this runs (not relying on this function alone) — defense in
/// depth, at effectively no cost, against the two ever drifting apart.
///
/// Every [`LaneDraw`] is self-contained (its own clip/mask/transform is
/// already baked in at push time), so removing a span has no effect on
/// anything before or after it in the stream — this is a pure prefix step,
/// not a rewrite of the dispatch loop's own logic, which is why it can run
/// (and be tested) on its own, without a live GPU.
#[cfg(not(target_arch = "wasm32"))]
fn cull_offscreen_layers_and_backdrops(
    lane_draws: Vec<LaneDraw>,
    device_pixel_ratio_x: f32,
    device_pixel_ratio_y: f32,
    target_width: u32,
    target_height: u32,
) -> Vec<LaneDraw> {
    let mut keep = vec![true; lane_draws.len()];
    let mut i = 0usize;
    while i < lane_draws.len() {
        match &lane_draws[i] {
            LaneDraw::Backdrop { clip, .. } => {
                if resolved_scissor(*clip, target_width, target_height).is_none() {
                    keep[i] = false;
                }
                i += 1;
            }
            LaneDraw::Scrim(scrim) => {
                let dpr = [device_pixel_ratio_x, device_pixel_ratio_y];
                keep[i] = scrim.region(dpr, (target_width, target_height)).is_some();
                i += 1;
            }
            LaneDraw::PushLayer(rect, _, clip) => {
                // Same pairing search the dispatch loop's own `PushLayer`
                // arm does — see that arm's own comment for why the very
                // next `PopLayer` is always the match.
                let children_start = i + 1;
                let children_end = lane_draws[children_start..]
                    .iter()
                    .position(|d| matches!(d, LaneDraw::PopLayer))
                    .map(|offset| children_start + offset)
                    .expect(
                        "every LaneDraw::PushLayer must have a matching \
                         LaneDraw::PopLayer (#533: Scene::push_layer/pop_layer \
                         are always pushed in pairs)",
                    );
                if layer_scissor(
                    *rect,
                    *clip,
                    device_pixel_ratio_x,
                    device_pixel_ratio_y,
                    target_width,
                    target_height,
                )
                .is_none()
                {
                    for slot in keep.iter_mut().take(children_end + 1).skip(i) {
                        *slot = false;
                    }
                }
                i = children_end + 1;
            }
            LaneDraw::PopLayer => unreachable!(
                "every LaneDraw::PopLayer is consumed by its own PushLayer's \
                 handling above, never visited on its own"
            ),
            _ => i += 1,
        }
    }
    lane_draws
        .into_iter()
        .zip(keep)
        .filter_map(|(draw, keep)| keep.then_some(draw))
        .collect()
}

/// Collect the [`PlacedSlugGlyph`]s carried by a primitive slice, in order.
///
/// This is the scene-level seam between the renderer and the
/// `mikui-vector2d-wgpu` adapter (#66): scenes carry Slug glyphs as
/// [`Primitive::SlugGlyph`] variants, and the ordered render path hands each
/// `SlugGlyphs` command's slice here to recover the glyphs for that lane run.
/// #67's outline text system emits these primitives directly, so its glyphs
/// flow through with no further renderer change. Glyphs are cloned (an
/// `Arc<SlugGlyph>` clone is cheap) so the returned owned `Vec` can back a GPU
/// upload outliving the borrowed scene.
///
/// The fill color is **linearized here**, at the render boundary, exactly as
/// [`gui_vertices`] linearizes triangle colors — the Slug lane composites into
/// the linear intermediate, so its authored sRGB-perceptual color must become
/// linear before the coverage shader multiplies it by alpha. Before Sprint 8
/// this lane skipped linearization (it drew straight into an sRGB surface),
/// which composited Slug text in a different space than the UI lane. The
/// size-independent blob (curves/bands) is untouched.
///
/// `transform` (#267 review follow-up) is the active transform in effect for
/// this primitive range — `None` for an untransformed caller, equivalent to
/// [`crate::types::ActiveTransform::IDENTITY`]. Opacity is a plain CPU-side
/// alpha multiply on a color this function already computes. Rotation and
/// uniform scale are applied by reaching into [`PlacedSlugGlyph::rotation`]/
/// `origin_px`/`scale_px_per_unit` — the *only* knobs the adapter exposes for
/// a pre-encoded glyph blob (unlike [`vector_path_paints`]'s `PlacedVectorPath`/
/// `PlacedStroke`, which can instead fold a transform straight into the
/// path's own geometry via `VectorPath::transform`, since those are encoded
/// fresh every frame — see that function's own doc). A node whose text
/// renders through Slug must transform the same way the triangle/Image/
/// Shadow lanes do: a `set_opacity`/`set_rotation`/`set_scale` on a themed
/// `Card`, say, must not leave its label fixed in place while its chrome
/// rotates and scales around it.
#[cfg(feature = "slug")]
fn scene_slug_glyphs(
    primitives: &[crate::Primitive],
    transform: Option<&crate::types::ActiveTransform>,
) -> Vec<PlacedSlugGlyph> {
    let transform = transform
        .copied()
        .unwrap_or(crate::types::ActiveTransform::IDENTITY);
    let opacity = transform.opacity;
    // `transform.affine` is always a similarity (uniform scale + rotation,
    // never skew) — see `Affine2::around_pivot`/`compose`'s own docs — so
    // decomposing it into a single scale factor and a single rotation angle
    // this way is exact, not an approximation, no matter how many ancestor
    // `Primitive::PushTransform` scopes have already composed into it.
    let node_scale = transform.affine.a.hypot(transform.affine.b);
    let node_rotation = transform.affine.b.atan2(transform.affine.a);
    primitives
        .iter()
        .filter_map(|p| match p {
            crate::Primitive::SlugGlyph(glyph) => {
                use crate::types::srgb_to_linear;
                let [r, g, b, a] = glyph.color;
                // #267 review follow-up: `set_scale(node, 0.0)` (or any
                // active transform collapsing toward zero scale) must make
                // the glyph actually disappear — skip it outright rather
                // than hand `pack`/`vs_slug`'s per-pixel divide a near-zero
                // divisor, which blows up to `inf`/`NaN` instead. Gated on
                // `node_scale` (the *transform's own* scale factor), not the
                // combined placement scale: an untransformed caller
                // (`transform: None`) always has `node_scale == 1.0`, so
                // this can never change behavior for a pre-existing glyph
                // whose own `scale_px_per_unit` happened to be tiny — that
                // case is unaffected by this PR and still falls through to
                // `pack`/`vs_slug`'s pre-existing `.max(f32::EPSILON)`
                // clamp, same as before #267.
                if node_scale.abs() < MIN_VISIBLE_SCALE_PX_PER_UNIT {
                    return None;
                }
                let origin = transform.affine.apply(crate::types::Point::new(
                    glyph.origin_px[0],
                    glyph.origin_px[1],
                ));
                Some(PlacedSlugGlyph {
                    color: [
                        srgb_to_linear(r),
                        srgb_to_linear(g),
                        srgb_to_linear(b),
                        a * opacity,
                    ],
                    origin_px: [origin.x, origin.y],
                    scale_px_per_unit: glyph.scale_px_per_unit * node_scale,
                    rotation: glyph.rotation + node_rotation,
                    // `pack`'s small-text baseline snap compares this
                    // against a fixed physical-pixel threshold — it must
                    // reflect the glyph's actual *on-screen* cap height
                    // under the active transform's scale, not its
                    // pre-transform one, or a node-scaled-up small font
                    // would wrongly keep snapping (and a scaled-down large
                    // one would wrongly skip it).
                    cap_height_px: glyph.cap_height_px * node_scale,
                    ..glyph.clone()
                })
            }
            _ => None,
        })
        .collect()
}

/// Below this placement scale, a Slug glyph or vector path is treated as
/// fully collapsed and skipped outright (#267 review follow-up) — see
/// [`scene_slug_glyphs`]/[`vector_path_paints`]. Deliberately *not*
/// `f32::EPSILON`: that is small enough that a near-zero divide in
/// `pack`/`vs_slug` can still overflow toward `inf`/`NaN` before the result
/// ever reaches a meaningful coverage test, and visually a sub-this-scale
/// shape is indistinguishable from invisible anyway.
///
/// `pub(crate)` so `slug_text::expand_slug_text` can reuse the exact same
/// threshold when deciding whether an ancestor `PushTransform`'s own
/// collapsed-toward-zero scale is even worth folding into a hint key — see
/// that threading's own doc for why a *literal* zero would otherwise reach
/// `hint_outline` as a `scale_px_per_unit` of `0.0`.
#[cfg(feature = "slug")]
pub(crate) const MIN_VISIBLE_SCALE_PX_PER_UNIT: f32 = 1e-4;

#[cfg(feature = "slug")]
type VectorPathDraw<'a> = (
    &'a crate::types::PlacedVectorPath,
    Option<(&'a mikui_vector2d_wgpu::VectorPath, crate::types::Color)>,
);

/// Collect vector path draws in scene order, retaining the shared placement
/// and unmodified colors for lowering in [`vector_path_paints`].
#[cfg(feature = "slug")]
fn scene_vector_paths(primitives: &[crate::Primitive]) -> Vec<VectorPathDraw<'_>> {
    primitives
        .iter()
        .filter_map(|p| match p {
            crate::Primitive::VectorPath(placed) => Some((placed, None)),
            crate::Primitive::VectorPathWithBorder {
                fill,
                border,
                border_color,
            } => Some((fill, Some((border.as_ref(), *border_color)))),
            _ => None,
        })
        .collect()
}

/// Lower scene-level [`crate::types::PlacedVectorPath`]s to the adapter's
/// ordered [`PathPaint`] list (#139), preserving scene order: each
/// primitive's fill (if any) is pushed before its own stroke (if any), so a
/// primitive's stroke never paints over a *later* primitive's fill when
/// several vector paths coalesce into one `VectorPath` command — see
/// [`SlugAdapter::prepare_path_paints`]'s ordering contract, which this
/// function exists to satisfy (`prepare_paths`'s fills-then-strokes grouping
/// would reorder an interleaved run otherwise).
///
/// Colors are **linearized here**, at the render boundary, exactly as
/// [`scene_slug_glyphs`] does for Slug glyphs — `fill_color`/`stroke_color`
/// are authored sRGB-perceptual and the Slug lane composites into the linear
/// intermediate (ADR 0006). `stroke`'s width/caps/joins/dash pass straight
/// through unchanged to [`AdapterPlacedStroke`] — no local reinterpretation of
/// stroke units; `width_px` is already in the path's own unit space, scaled
/// to screen pixels by `scale_px_per_unit` downstream exactly as the fill
/// geometry is (see `mikui_vector2d_wgpu::PlacedStroke`'s own docs). An item
/// with neither `fill_color` nor `stroke` set paints nothing and contributes
/// no paint to the result (checked here, not deferred to
/// `encode_fill`/`encode_stroke`, though those would also skip it).
///
/// `transform` (#267 review follow-up) is the active transform in effect for
/// this primitive range — `None` for an untransformed caller, equivalent to
/// [`crate::types::ActiveTransform::IDENTITY`]. Ordinary paths scale each
/// paint's alpha here. A bordered fill carries opacity to the shader for
/// application after compositing the two paints. The node's similarity
/// transform applies to placement after the authored path transform.
#[cfg(feature = "slug")]
fn vector_path_paints(
    paths: &[VectorPathDraw<'_>],
    transform: Option<&crate::types::ActiveTransform>,
) -> (Vec<PathPaint>, f32) {
    let transform = transform
        .copied()
        .unwrap_or(crate::types::ActiveTransform::IDENTITY);
    let opacity = transform.opacity;
    // Same similarity decomposition as `scene_slug_glyphs` — exact, not an
    // approximation, since `transform.affine` is never a skew.
    let node_scale = transform.affine.a.hypot(transform.affine.b);
    let node_rotation = transform.affine.b.atan2(transform.affine.a);
    let mut paints = Vec::with_capacity(paths.len() * 2);
    for &(placed, border) in paths {
        let scale_px_per_unit = placed.scale_px_per_unit * node_scale;
        // #267 review follow-up: `set_scale(node, 0.0)` must make the
        // path's fill/stroke actually disappear — same "skip outright,
        // don't let a near-zero scale divide blow up downstream" guard as
        // `scene_slug_glyphs`'s `MIN_VISIBLE_SCALE_PX_PER_UNIT`, gated on
        // `node_scale` (the transform's own factor, always `1.0` for an
        // untransformed `None` caller) rather than the combined placement
        // scale — see that function's own comment for why.
        if node_scale.abs() < MIN_VISIBLE_SCALE_PX_PER_UNIT {
            continue;
        }
        let origin = transform.affine.apply(crate::types::Point::new(
            placed.origin_px[0],
            placed.origin_px[1],
        ));
        let origin_px = [origin.x, origin.y];
        if let Some(fill_color) = placed.fill_color {
            let mut fill = AdapterPlacedVectorPath {
                path: (*placed.path).clone(),
                origin_px,
                scale_px_per_unit,
                color: fill_color.to_linear_rgba(),
            };
            if let Some((border, color)) = border {
                paints.push(PathPaint::BorderedFill {
                    fill,
                    border: border.clone(),
                    border_color: color.to_linear_rgba(),
                    opacity,
                });
                continue;
            }
            fill.color[3] *= opacity;
            paints.push(PathPaint::Fill(fill));
        }
        if let Some(stroke) = &placed.stroke {
            let mut color = placed.stroke_color.to_linear_rgba();
            color[3] *= opacity;
            paints.push(PathPaint::Stroke(AdapterPlacedStroke {
                path: (*placed.path).clone(),
                stroke: stroke.clone(),
                origin_px,
                scale_px_per_unit,
                color,
            }));
        }
    }
    (paints, node_rotation)
}

/// Switch the `CAMetalLayer` backing `surface` into synchronous-present mode
/// (`presentsWithTransaction = true`) — the **root-cause** fix for the macOS
/// fast-resize jerk (#101).
///
/// The jerk is a presentation-layer race, not an event-scheduling one (the
/// v0.9.3 `about_to_wait` pump and the #117 `CursorMoved` M2 bridge both
/// operate at the event layer and could not close it). AppKit commits a new
/// window's bounds inside a `CATransaction`, but by default
/// (`presentsWithTransaction = false`) `CAMetalLayer` presents its drawable on
/// an independent, asynchronous timeline. During a live-resize the window rect
/// jumps to the new size before the matching drawable is scheduled, so Core
/// Animation stretches the previous (stale-size) drawable into the new rect for
/// one or more frames — the visible vibration.
///
/// Flipping the layer to `presentsWithTransaction = true` makes presentation
/// synchronous: wgpu-hal's Metal `present` then commits the command buffer,
/// `waitUntilScheduled()`, and calls `drawable.present()` *inside the current
/// `CATransaction`* (see wgpu-hal `metal::Queue::present`). The drawable resize
/// and the window-rect resize commit atomically — no stretch frame. The flag is
/// re-read by wgpu-hal on every `acquire_texture`, so setting it once after
/// `configure` (the layer property persists across reconfigures) is sufficient.
///
/// macOS-only: other backends have no `CAMetalLayer` and no such race, so the
/// call is compile-time gated by the `#[cfg(target_os = "macos")]` at the call
/// site. No public API change; the surface keeps the standard wgpu present
/// path on every other platform.
///
/// References: Tristan Hume, "Glitchless Metal Window Resizing"
/// (<https://thume.ca/2019/06/19/glitchless-metal-window-resizing/>); Raph
/// Levien, "The smooth resize test"
/// (<https://raphlinus.github.io/rust/gui/2019/06/21/smooth-resize-test.html>);
/// wgpu#1168; winit#3644.
#[cfg(target_os = "macos")]
#[allow(unsafe_code)]
fn enable_presents_with_transaction(surface: &wgpu::Surface<'_>) {
    // SAFETY: `as_hal` yields the live HAL surface for the current backend; we
    // only read its `CAMetalLayer` and flip one boolean property on it. We do
    // not destroy or alias any wgpu-owned resource, and the returned guard is
    // dropped at the end of this scope (well before the surface is used by the
    // GPU), satisfying `as_hal`'s safety contract. The `None` arm (a non-Metal
    // surface, impossible under this `cfg`) is a silent no-op.
    unsafe {
        if let Some(hal_surface) = surface.as_hal::<wgpu::hal::api::Metal>() {
            hal_surface
                .render_layer()
                .lock()
                .setPresentsWithTransaction(true);
        }
    }
}

// wgpu-hal 30.0.1 Metal ignores acquire_texture's timeout and disables
// CAMetalLayer's one-second nextDrawable timeout on *every* configure.
// Restore it for the AppKit and UIKit loops, including after a suboptimal
// present. Keep acquisition on main: the HAL also queries NSWindow there.
#[cfg(any(target_os = "macos", target_os = "ios"))]
#[allow(unsafe_code)]
fn enable_drawable_timeout(surface: &wgpu::Surface<'_>) {
    // SAFETY: both instances are Metal-only. We mutate only this layer
    // property under the HAL lock, dropping both guards before acquisition.
    let metal = unsafe { surface.as_hal::<wgpu::hal::api::Metal>() }
        .expect("the loop requires a Metal surface");
    metal
        .render_layer()
        .lock()
        .setAllowsNextDrawableTimeout(true);
}

/// The limits to ask a device for: wgpu's defaults, lowered where the adapter
/// offers less. Never more than the defaults.
#[cfg(not(target_arch = "wasm32"))]
fn limits_to_ask(adapter: &wgpu::Limits) -> wgpu::Limits {
    wgpu::Limits::default().or_worse_values_from(adapter)
}

/// [`limits_to_ask`] for `adapter`.
#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn device_limits(adapter: &wgpu::Adapter) -> wgpu::Limits {
    let limits = adapter.limits();
    #[cfg(test)]
    let limits = limit_cap::apply(limits);
    limits_to_ask(&limits)
}

/// Lets a test read the limits of a smaller GPU from an adapter, on its own
/// thread.
#[cfg(all(test, not(target_arch = "wasm32")))]
pub(super) mod limit_cap {
    use std::cell::Cell;

    thread_local! {
        static CAPPED: Cell<bool> = const { Cell::new(false) };
    }

    /// Ends the cap when dropped.
    pub(crate) struct Capped(());

    impl Drop for Capped {
        fn drop(&mut self) {
            CAPPED.set(false);
        }
    }

    /// 4 colour attachments, 15 inter-stage variables and 4096 px textures, as
    /// a Raspberry Pi 4 has them.
    #[cfg_attr(not(feature = "gpu-tests"), allow(dead_code))]
    pub(crate) fn small_gpu() -> Capped {
        CAPPED.set(true);
        Capped(())
    }

    pub(super) fn apply(mut limits: wgpu::Limits) -> wgpu::Limits {
        if CAPPED.get() {
            limits.max_color_attachments = limits.max_color_attachments.min(4);
            limits.max_inter_stage_shader_variables =
                limits.max_inter_stage_shader_variables.min(15);
            limits.max_texture_dimension_1d = limits.max_texture_dimension_1d.min(4096);
            limits.max_texture_dimension_2d = limits.max_texture_dimension_2d.min(4096);
        }
        limits
    }
}

/// Shared `DeviceDescriptor` of window devices and of
/// `offscreen::OffscreenRenderer`: no extra features, and the limits given,
/// which are [`device_limits`] unless a caller of the offscreen renderer chose
/// its own.
#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn device_descriptor(required_limits: wgpu::Limits) -> wgpu::DeviceDescriptor<'static> {
    wgpu::DeviceDescriptor {
        label: Some("mikui-graphics Device"),
        required_features: wgpu::Features::empty(),
        required_limits,
        experimental_features: wgpu::ExperimentalFeatures::disabled(),
        memory_hints: wgpu::MemoryHints::Performance,
        trace: wgpu::Trace::Off,
    }
}

/// Filter out resize requests that wgpu would reject. wgpu refuses to
/// configure a surface with width or height of 0, so the renderer treats
/// those as no-ops rather than calling `surface.configure` and panicking
/// on validation. Exposed at module scope so unit tests can cover the
/// resize zero-guard without standing up a real adapter.
#[cfg(not(target_arch = "wasm32"))]
fn clamp_resize(width: u32, height: u32) -> Option<(u32, u32)> {
    if width == 0 || height == 0 {
        None
    } else {
        Some((width, height))
    }
}

/// MSAA capability probe. Returns `preferred` when the intermediate color
/// format advertises support for it, otherwise falls back to `1`. The UI
/// pass has no depth attachment so only the color format matters — the
/// reference also probes the depth format because its scene pass binds
/// depth in the same pipeline.
///
/// `supports_per_sample_shading` (#533 review round 6) forces `1` as well,
/// regardless of what the color format advertises: it's the adapter's own
/// `wgpu::DownlevelFlags::MULTISAMPLED_SHADING` bit (`@builtin(sample_index)`
/// as a shader *input*, which `disabled_layer_msaa.wgsl`'s two entry points
/// both declare — see that file's own top doc for why `MULTISAMPLED_SHADING`
/// specifically is the relevant capability, not multisampling in general).
/// Gating the renderer's *whole* `sample_count` on it here, rather than
/// giving `DisabledLayerCompositor` its own separate fallback path while the
/// rest of the renderer stays multisampled, was a deliberate choice
/// (#533 review round 6 decision): the latter needs real-but-unjustified
/// extra plumbing (the layer's own children would need to render into a
/// multisampled attachment then *resolve* into a 1x one just for this one
/// compositor, while every other lane keeps using the adapter's real
/// multisampled attachment directly) and would complicate round 5's
/// disabled-layer capability (whether a layer marker gets emitted at
/// all must not also depend on *how* this one compositor
/// happens to be degrading under MSAA). An adapter lacking this capability
/// (GLES below 3.2, or Vulkan without `sampleRateShading`) loses MSAA
/// renderer-wide instead — a visible but honest trade: no silent per-widget
/// AA-quality difference depending on whether a button happens to be
/// disabled.
#[cfg(not(target_arch = "wasm32"))]
fn pick_sample_count(
    color_flags: wgpu::TextureFormatFeatureFlags,
    preferred: u32,
    supports_per_sample_shading: bool,
) -> u32 {
    if preferred <= 1 || !supports_per_sample_shading {
        return 1;
    }
    if color_flags.sample_count_supported(preferred) {
        preferred
    } else {
        1
    }
}

/// Keep linear storage for transparent or non-SDR surfaces and for adapters
/// that can't run the complete opaque frame at its existing sample count.
#[cfg(not(target_arch = "wasm32"))]
fn pick_intermediate_format(
    config: &wgpu::SurfaceConfiguration,
    requested_transparency: bool,
    backend: wgpu::Backend,
    sample_count: u32,
    features: wgpu::TextureFormatFeatures,
) -> wgpu::TextureFormat {
    use wgpu::{TextureFormat, TextureFormatFeatureFlags as Flags, TextureUsages as Usage};

    // Both scene pipelines and scratch resources use this format. Blur and
    // present sample it, and the 1x disabled layer copies a backdrop into it.
    let required_usages =
        Usage::RENDER_ATTACHMENT | Usage::TEXTURE_BINDING | Usage::COPY_SRC | Usage::COPY_DST;
    if !requested_transparency
        && config.alpha_mode == wgpu::CompositeAlphaMode::Opaque
        && matches!(
            config.color_space,
            wgpu::SurfaceColorSpace::Auto | wgpu::SurfaceColorSpace::Srgb
        )
        && matches!(
            config.format,
            TextureFormat::Rgba8Unorm
                | TextureFormat::Rgba8UnormSrgb
                | TextureFormat::Bgra8Unorm
                | TextureFormat::Bgra8UnormSrgb
        )
        && features.allowed_usages.contains(required_usages)
        && features
            .flags
            .contains(Flags::BLENDABLE | Flags::FILTERABLE)
        && features.flags.sample_count_supported(sample_count)
        // Resolve support alone says nothing about the space used to average
        // sRGB samples. Use the verified Metal path for multisampled sRGB.
        && (sample_count == 1
            || (backend == wgpu::Backend::Metal
                && features.flags.contains(Flags::MULTISAMPLE_RESOLVE)))
    {
        OPAQUE_INTERMEDIATE_FORMAT
    } else {
        INTERMEDIATE_FORMAT
    }
}

/// Alpha mode matching the premultiplied surface output of `present.wgsl`.
/// Metal advertises `PostMultiplied` and uses it to set CAMetalLayer
/// non-opaque. Core Animation still consumes premultiplied RGB. Other
/// backends use wgpu's explicit `PreMultiplied` contract.
#[cfg(not(target_arch = "wasm32"))]
fn transparent_alpha_mode_for(backend: wgpu::Backend) -> wgpu::CompositeAlphaMode {
    if backend == wgpu::Backend::Metal {
        wgpu::CompositeAlphaMode::PostMultiplied
    } else {
        wgpu::CompositeAlphaMode::PreMultiplied
    }
}

/// For transparent requests, prefer the backend's matching alpha mode,
/// then Opaque. Fall back to the first advertised mode when necessary.
#[cfg(not(target_arch = "wasm32"))]
fn pick_alpha_mode(
    alpha_modes: &[wgpu::CompositeAlphaMode],
    transparent: bool,
    backend: wgpu::Backend,
) -> Option<wgpu::CompositeAlphaMode> {
    let first = alpha_modes.first().copied();
    if !transparent {
        return first;
    }
    let preferred = transparent_alpha_mode_for(backend);
    alpha_modes
        .iter()
        .copied()
        .find(|mode| *mode == preferred)
        .or_else(|| {
            alpha_modes
                .iter()
                .copied()
                .find(|mode| *mode == wgpu::CompositeAlphaMode::Opaque)
        })
        .or(first)
}

/// Whether a renderer is *really* transparent, after [`pick_alpha_mode`]'s
/// own fallback — never just the raw `requested` flag (#558 vibrancy
/// review round 10, Finding 1). `requested: true` only becomes real
/// transparency if the surface actually ended up on *this specific
/// backend's* real match for this renderer's premultiplied shader output
/// ([`transparent_alpha_mode_for`] — `PostMultiplied` on Metal,
/// `PreMultiplied` everywhere else), not merely *some* alpha-compositing
/// mode in the abstract (#558 vibrancy review round 15, advisor-caught
/// follow-up to Finding 1: `pick_alpha_mode`'s own degenerate fallback
/// chain can still return `PostMultiplied` off Metal — e.g. a surface
/// advertising only `[PostMultiplied]`, with neither this backend's real
/// `PreMultiplied` nor even `Opaque` on offer — and an earlier version of
/// this function accepted *either* mode on *any* backend, which would
/// have told the caller that degenerate case achieved real transparency
/// when picking `PostMultiplied` there instead double-multiplies alpha,
/// exactly the bug Finding 1 itself reports). When the real mode doesn't
/// match (the fallback above, or a plain `Opaque` fallback), the
/// compositor either double-multiplies or ignores alpha entirely — so
/// [`Renderer::set_clear_color`]'s own alpha-preserving premultiply must
/// not run either, or a `(theme_rgb, 0.0)` clear color (intentionally
/// see-through *through* a transparent surface) instead becomes a
/// stored `(0, 0, 0, 0)` that a non-alpha-aware compositor paints as
/// solid black. A pure function over the already-picked `alpha_mode` and
/// `backend` (rather than re-deriving either) so it's unit-testable
/// without a real GPU, mirroring [`pick_alpha_mode`]'s own shape.
#[cfg(not(target_arch = "wasm32"))]
fn effective_transparent(
    requested: bool,
    alpha_mode: wgpu::CompositeAlphaMode,
    backend: wgpu::Backend,
) -> bool {
    requested && alpha_mode == transparent_alpha_mode_for(backend)
}

/// Picks this surface's `wgpu::TextureFormat` (#558 vibrancy review round
/// 4). Pure over the advertised `formats` slice, mirroring
/// [`pick_alpha_mode`]'s own shape so it's unit-testable without a real
/// GPU.
///
/// `transparent = false` is the pre-existing behavior exactly: prefer an
/// sRGB-*view* format (the GPU applies the linear → sRGB OETF
/// automatically on write to such a view), falling back to `formats[0]`.
///
/// Transparent surfaces prefer a non-sRGB format so the shader can write
/// premultiplied sRGB bytes directly. With an sRGB-only surface the shader
/// compensates for the attachment's encode. Either preference falls back
/// to the first advertised format.
#[cfg(not(target_arch = "wasm32"))]
fn pick_surface_format(
    formats: &[wgpu::TextureFormat],
    transparent: bool,
) -> Option<wgpu::TextureFormat> {
    let first = formats.first().copied();
    if transparent {
        formats.iter().copied().find(|f| !f.is_srgb()).or(first)
    } else {
        formats.iter().copied().find(|f| f.is_srgb()).or(first)
    }
}

/// Premultiply a clear color's linear RGB by its own alpha when
/// `transparent` (#558 vibrancy review round 2, Finding 1) — a pure
/// function so [`Renderer::set_clear_color`]'s invariant is unit-testable
/// without a real GPU.
///
/// Every lane that draws into the shared UI intermediate
/// ([`build_ui_pipeline`] and friends) uses `wgpu::BlendState::
/// ALPHA_BLENDING`, whose color component computes
/// `out.rgb = src.rgb*src.a + dst.rgb*(1-src.a)` against whatever `dst`
/// (the clear, the first time) already holds. If `dst.rgb` is nonzero
/// while `dst.a` is `0.0` — e.g. a theme's opaque `surface` color with
/// alpha forced to `0.0` for vibrancy — that leftover RGB leaks into
/// every later draw proportional to `1 - src.a`: a 50%-opacity black
/// rect over a light theme's clear would blend to mid-gray instead of
/// black at 50% coverage. Forcing `dst.rgb` to `0.0` whenever `dst.a` is
/// `0.0` (and, more generally, scaling by whatever alpha is given) keeps
/// the destination a valid premultiplied-alpha representation from the
/// very first clear — and, by induction, `ALPHA_BLENDING`'s own formula
/// keeps it premultiplied through any number of further draws, which is
/// the representation `present.wgsl` uses to produce premultiplied sRGB
/// output. [`pick_alpha_mode`]'s two
/// backend-dependent choices (`PreMultiplied` off Metal, `PostMultiplied`
/// on it) match that output.
///
/// The opaque case (`transparent: false`) forces alpha to `1.0` exactly
/// as `set_clear_color` always has — premultiplying by `1.0` is a no-op,
/// so this never changes existing (non-vibrancy) rendering.
#[cfg(not(target_arch = "wasm32"))]
fn premultiply_clear(r: f32, g: f32, b: f32, a: f32, transparent: bool) -> [f32; 4] {
    if transparent {
        [r * a, g * a, b * a, a]
    } else {
        [r, g, b, 1.0]
    }
}

/// Build the UI triangle pipeline against `format`, drawing through
/// `fragment_entry_point` — `"fs_ui_triangles"` (pass-through linear) for the
/// standalone path's linear intermediate, or
/// `"fs_ui_triangles_encode_srgb"` for [`embedded::EmbeddedRenderer`] drawing
/// directly into a host target format with no automatic sRGB encode on
/// write. See `ui_triangles.wgsl` for both entry points.
///
/// Every real dispatch path now builds [`build_ui_pipeline_clip_masked`]
/// instead (#511) — this plain variant is kept only for the standalone
/// GPU acceptance tests (`*_vector_gpu.rs`, `backdrop.rs`'s own `gpu`
/// test module) that build a pipeline directly, all gated behind
/// `gpu-tests`, hence the `cfg_attr` below (same pattern
/// `build_image_pipeline` uses).
#[cfg_attr(not(feature = "gpu-tests"), allow(dead_code))]
pub(crate) fn build_ui_pipeline(
    device: &wgpu::Device,
    format: wgpu::TextureFormat,
    sample_count: u32,
    fragment_entry_point: &str,
) -> wgpu::RenderPipeline {
    let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
        label: Some("mikui-graphics UI Shader"),
        source: wgpu::ShaderSource::Wgsl(include_str!("ui_triangles.wgsl").into()),
    });
    let layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
        label: Some("mikui-graphics UI Pipeline Layout"),
        bind_group_layouts: &[],
        immediate_size: 0,
    });
    let targets = [Some(wgpu::ColorTargetState {
        format,
        blend: Some(wgpu::BlendState::ALPHA_BLENDING),
        write_mask: wgpu::ColorWrites::ALL,
    })];
    device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
        label: Some("mikui-graphics UI Pipeline"),
        layout: Some(&layout),
        vertex: wgpu::VertexState {
            module: &shader,
            entry_point: Some("vs_ui_triangles"),
            compilation_options: wgpu::PipelineCompilationOptions::default(),
            buffers: &[Some(Vertex::layout())],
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

/// GPU byte layout of a [`ClipMask`] upload's fixed-size header, ahead of
/// its runtime-sized `entries` tail (WGSL requires a runtime-sized array
/// to be a storage-buffer struct's *last* member, hence the header-first
/// order — unlike the old fixed-capacity uniform-buffer design's trailing
/// `len`/pad fields). `dpr_x`/`dpr_y` (#511 second review round, bug 2)
/// are the frame's own device pixel ratio, carried once here rather than
/// baked into each [`ClipMaskEntry`] — see [`apply_clip_mask_primitive`]'s
/// own doc for why. `#[repr(C)]` + [`bytemuck::Pod`]: this is the exact
/// byte layout `ui_triangles.wgsl`'s matching `ClipMask` struct's own
/// four leading fields pin against.
#[repr(C)]
#[derive(Debug, Clone, Copy, Pod, Zeroable)]
struct ClipMaskHeader {
    len: u32,
    dpr_x: f32,
    dpr_y: f32,
    _pad: u32,
}

/// The bind group layout every #511 clip-masked pipeline adds, at a single
/// `@binding(0)` fragment-visible **storage** buffer (not uniform — see
/// [`ClipMask`]'s own doc for why this must hold an unbounded number of
/// active entries) — see `ui_triangles.wgsl`'s `ClipMask`/`ClipMaskEntry`
/// for the byte layout this must stay compatible with. Shared by every
/// clip-masked pipeline (`fs_ui_triangles_clip_masked[_encode_srgb]`, the
/// image/backdrop/shadow/Slug counterparts) — the buffer's shape is
/// identical everywhere, so one layout, built once per owning adapter,
/// covers all of them.
pub(crate) fn build_clip_mask_bind_group_layout(device: &wgpu::Device) -> wgpu::BindGroupLayout {
    device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
        label: Some("mikui-graphics Clip Mask Bind Group Layout"),
        entries: &[wgpu::BindGroupLayoutEntry {
            binding: 0,
            visibility: wgpu::ShaderStages::FRAGMENT,
            ty: wgpu::BindingType::Buffer {
                ty: wgpu::BufferBindingType::Storage { read_only: true },
                has_dynamic_offset: false,
                min_binding_size: None,
            },
            count: None,
        }],
    })
}

/// Upload `entries` (every currently-active [`ClipMaskEntry`], no cap) as
/// a fresh storage buffer — header first (see [`ClipMaskHeader`]), then
/// the entries themselves — and wrap it in a bind group against `layout`
/// (built once via [`build_clip_mask_bind_group_layout`]). Called for a
/// *non-default* mask, once a frame for equal masks in a window — see the
/// `noop_clip_mask_bind_group`, reused instead of calling this, for the
/// overwhelming common case where no rounded clip is active at all.
///
/// `entries.is_empty()` still uploads one zeroed, never-read entry rather
/// than a header-only buffer: wgpu computes a storage buffer's minimum
/// binding size as its fixed prefix plus *at least* one element of its
/// trailing runtime-sized array, and rejects a smaller buffer at bind-
/// group or pipeline-validation time — `dpr_x`/`dpr_y` matter only when
/// `len > 0` (the shader's own `clip_mask.len == 0u` early-out in every
/// consuming shader never reaches a point that would divide by them), so
/// any value is fine for the common empty-mask case.
#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn build_clip_mask_bind_group(
    device: &wgpu::Device,
    layout: &wgpu::BindGroupLayout,
    entries: &[ClipMaskEntry],
    dpr_x: f32,
    dpr_y: f32,
) -> wgpu::BindGroup {
    build_clip_mask_bind_group_with_size(device, layout, entries, dpr_x, dpr_y).0
}

/// Return the backing storage allocation before the bind group takes
/// ownership, including the required dummy entry for an empty mask.
fn build_clip_mask_bind_group_with_size(
    device: &wgpu::Device,
    layout: &wgpu::BindGroupLayout,
    entries: &[ClipMaskEntry],
    dpr_x: f32,
    dpr_y: f32,
) -> (wgpu::BindGroup, u64) {
    let header = ClipMaskHeader {
        len: entries.len() as u32,
        dpr_x,
        dpr_y,
        _pad: 0,
    };
    let mut contents = bytemuck::bytes_of(&header).to_vec();
    if entries.is_empty() {
        contents.extend_from_slice(bytemuck::bytes_of(&ClipMaskEntry {
            center: [0.0, 0.0],
            half_size: [0.0, 0.0],
            radii: [0.0; 4],
        }));
    } else {
        contents.extend_from_slice(bytemuck::cast_slice(entries));
    }
    let buffer = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
        label: Some("mikui-graphics Clip Mask Storage Buffer"),
        contents: &contents,
        usage: wgpu::BufferUsages::STORAGE,
    });
    let bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: Some("mikui-graphics Clip Mask Bind Group"),
        layout,
        entries: &[wgpu::BindGroupEntry {
            binding: 0,
            resource: buffer.as_entire_binding(),
        }],
    });
    (bind_group, buffer.size())
}

/// The #511 clip-masked counterpart to [`build_ui_pipeline`] — same shader
/// module, same vertex stage, but through `"fs_ui_triangles_clip_masked"`/
/// `"fs_ui_triangles_clip_masked_encode_srgb"` and a pipeline layout that
/// adds [`build_clip_mask_bind_group_layout`]'s bind group at `@group(0)`.
/// A genuinely separate function (not `build_ui_pipeline` with an extra
/// parameter) so every existing caller of that one — the ~15 standalone
/// pipeline/shader unit tests elsewhere in this crate, none of which
/// exercise `ScrollArea` clipping — keeps building the exact pipeline it
/// always has, with no new bind group to satisfy at draw time.
pub(crate) fn build_ui_pipeline_clip_masked(
    device: &wgpu::Device,
    format: wgpu::TextureFormat,
    sample_count: u32,
    fragment_entry_point: &str,
    clip_mask_layout: &wgpu::BindGroupLayout,
) -> wgpu::RenderPipeline {
    let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
        label: Some("mikui-graphics UI Shader"),
        source: wgpu::ShaderSource::Wgsl(include_str!("ui_triangles.wgsl").into()),
    });
    let layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
        label: Some("mikui-graphics UI Clip-Masked Pipeline Layout"),
        bind_group_layouts: &[Some(clip_mask_layout)],
        immediate_size: 0,
    });
    let targets = [Some(wgpu::ColorTargetState {
        format,
        blend: Some(wgpu::BlendState::ALPHA_BLENDING),
        write_mask: wgpu::ColorWrites::ALL,
    })];
    device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
        label: Some("mikui-graphics UI Clip-Masked Pipeline"),
        layout: Some(&layout),
        vertex: wgpu::VertexState {
            module: &shader,
            entry_point: Some("vs_ui_triangles"),
            compilation_options: wgpu::PipelineCompilationOptions::default(),
            buffers: &[Some(Vertex::layout())],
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

/// Create the intermediate color target
/// every lane composites into. `RENDER_ATTACHMENT` so it can be drawn into,
/// `TEXTURE_BINDING` so the present pass can sample it, and `COPY_SRC` (#533)
/// so [`DisabledLayerCompositor::composite`] can snapshot whatever's already
/// painted here into its own backdrop texture before a `PushLayer`/
/// `PopLayer` span's composite draw overwrites that same region — a plain
/// sample can't substitute, since by the time that composite runs it must
/// *write* this same view, and a still-open pass can't simultaneously read
/// and write one texture. Returns the backing [`wgpu::Texture`] alongside
/// the view (unlike every other caller here, which only ever needs the
/// view) because `copy_texture_to_texture` takes a `&wgpu::Texture`, not a
/// view — [`wgpu::TextureView`] alone can't address as a copy source.
#[cfg(not(target_arch = "wasm32"))]
fn create_intermediate_view(
    device: &wgpu::Device,
    format: wgpu::TextureFormat,
    width: u32,
    height: u32,
) -> (wgpu::Texture, wgpu::TextureView) {
    let texture = device.create_texture(&wgpu::TextureDescriptor {
        label: Some("mikui-graphics Linear Intermediate"),
        size: wgpu::Extent3d {
            width: width.max(1),
            height: height.max(1),
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format,
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT
            | wgpu::TextureUsages::TEXTURE_BINDING
            | wgpu::TextureUsages::COPY_SRC,
        view_formats: &[],
    });
    let view = texture.create_view(&wgpu::TextureViewDescriptor::default());
    (texture, view)
}

#[cfg(not(target_arch = "wasm32"))]
fn create_msaa_color_view(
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
        label: Some("mikui-graphics UI MSAA Color"),
        size: wgpu::Extent3d {
            width: width.max(1),
            height: height.max(1),
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count,
        dimension: wgpu::TextureDimension::D2,
        // The multisampled attachment must match the resolve target.
        format,
        // #533 review round 5: `TEXTURE_BINDING` on top of
        // `RENDER_ATTACHMENT` — `DisabledLayerCompositor::composite`'s own
        // MSAA path binds this exact view (its `draw_target`) as the
        // backdrop-copy pass's source, so it can snapshot the live
        // attachment per sample instead of a resolved average (see that
        // function's own doc). The only other reader of this texture is
        // `Renderer` itself (resolving it every UI pass segment), which
        // `TEXTURE_BINDING` doesn't change.
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING,
        view_formats: &[],
    });
    Some(texture.create_view(&wgpu::TextureViewDescriptor::default()))
}

/// Build the present pipeline (`present.wgsl`) that encodes the linear
/// intermediate onto the surface, returning it with its bind-group layout
/// (intermediate texture + sampler + `encode_srgb` uniform). The pass is always
/// single-sampled — MSAA lives in the intermediate, already resolved by the
/// time the present pass runs.
#[cfg_attr(not(all(test, feature = "gpu-tests")), allow(dead_code))]
fn build_present_pipeline(
    device: &wgpu::Device,
    surface_format: wgpu::TextureFormat,
) -> (wgpu::RenderPipeline, wgpu::BindGroupLayout) {
    let bind_group_layout = build_present_bind_group_layout(device);
    let (shader, layout) = build_present_shader_and_layout(device, &bind_group_layout);
    let pipeline = build_present_pipeline_variant(device, surface_format, &shader, &layout);
    (pipeline, bind_group_layout)
}

fn build_present_bind_group_layout(device: &wgpu::Device) -> wgpu::BindGroupLayout {
    device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
        label: Some("mikui-graphics Present Bind Group Layout"),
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
    })
}

/// The parts of the present pipeline that do not depend on the surface format.
fn build_present_shader_and_layout(
    device: &wgpu::Device,
    bind_group_layout: &wgpu::BindGroupLayout,
) -> (wgpu::ShaderModule, wgpu::PipelineLayout) {
    let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
        label: Some("mikui-graphics Present Shader"),
        source: wgpu::ShaderSource::Wgsl(include_str!("present.wgsl").into()),
    });
    let layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
        label: Some("mikui-graphics Present Pipeline Layout"),
        bind_group_layouts: &[Some(bind_group_layout)],
        immediate_size: 0,
    });
    (shader, layout)
}

fn build_present_pipeline_variant(
    device: &wgpu::Device,
    surface_format: wgpu::TextureFormat,
    shader: &wgpu::ShaderModule,
    layout: &wgpu::PipelineLayout,
) -> wgpu::RenderPipeline {
    let targets = [Some(wgpu::ColorTargetState {
        format: surface_format,
        // Opaque overwrite — the present pass fully replaces the surface.
        blend: None,
        write_mask: wgpu::ColorWrites::ALL,
    })];
    device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
        label: Some("mikui-graphics Present Pipeline"),
        layout: Some(layout),
        vertex: wgpu::VertexState {
            module: shader,
            entry_point: Some("vs_present"),
            compilation_options: wgpu::PipelineCompilationOptions::default(),
            buffers: &[],
        },
        primitive: wgpu::PrimitiveState::default(),
        depth_stencil: None,
        multisample: wgpu::MultisampleState::default(),
        fragment: Some(wgpu::FragmentState {
            module: shader,
            entry_point: Some("fs_present"),
            compilation_options: wgpu::PipelineCompilationOptions::default(),
            targets: &targets,
        }),
        multiview_mask: None,
        cache: None,
    })
}

fn create_present_sampler(device: &wgpu::Device) -> wgpu::Sampler {
    device.create_sampler(&wgpu::SamplerDescriptor {
        label: Some("mikui-graphics Present Sampler"),
        address_mode_u: wgpu::AddressMode::ClampToEdge,
        address_mode_v: wgpu::AddressMode::ClampToEdge,
        address_mode_w: wgpu::AddressMode::ClampToEdge,
        // 1:1 size-matched blit — nearest is exact and needs no filtering.
        mag_filter: wgpu::FilterMode::Nearest,
        min_filter: wgpu::FilterMode::Nearest,
        mipmap_filter: wgpu::MipmapFilterMode::Nearest,
        ..Default::default()
    })
}

/// Packs present.wgsl's 16-byte uniform. The first flag selects shader-side
/// sRGB encoding. The second enables alpha-aware encoding on sRGB attachments.
fn present_flags_bytes(surface_is_srgb: bool, transparent: bool) -> [u32; 4] {
    [u32::from(!surface_is_srgb), u32::from(transparent), 0, 0]
}

/// Fixed for the surface's lifetime. See [`present_flags_bytes`] for the
/// uniform's layout contract.
fn create_present_flags_buffer(
    device: &wgpu::Device,
    surface_is_srgb: bool,
    transparent: bool,
) -> wgpu::Buffer {
    let data = present_flags_bytes(surface_is_srgb, transparent);
    device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
        label: Some("mikui-graphics Present Flags"),
        contents: bytemuck::cast_slice(&data),
        usage: wgpu::BufferUsages::UNIFORM,
    })
}

fn create_present_bind_group(
    device: &wgpu::Device,
    layout: &wgpu::BindGroupLayout,
    intermediate_view: &wgpu::TextureView,
    sampler: &wgpu::Sampler,
    flags_buffer: &wgpu::Buffer,
) -> wgpu::BindGroup {
    device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: Some("mikui-graphics Present Bind Group"),
        layout,
        entries: &[
            wgpu::BindGroupEntry {
                binding: 0,
                resource: wgpu::BindingResource::TextureView(intermediate_view),
            },
            wgpu::BindGroupEntry {
                binding: 1,
                resource: wgpu::BindingResource::Sampler(sampler),
            },
            wgpu::BindGroupEntry {
                binding: 2,
                resource: flags_buffer.as_entire_binding(),
            },
        ],
    })
}

/// Single-sample, readable sRGB storage for an opaque SDR browser canvas.
#[cfg(target_arch = "wasm32")]
pub mod browser_present;

/// #496: `local_pos`/`rect_size`/`corner_radii`/`stroke_width`/`aa_mode`
/// feed `ui_triangles.wgsl`'s per-fragment rounded-rect SDF coverage test —
/// see that shader's `quad_color` for how they combine, and
/// [`QuadAA`](crate::types::QuadAA) for the CPU-side convention `gui_vertices`
/// lowers below. `aa_mode == 0.0` (every triangle that isn't a rounded-rect
/// `Quad` fill/stroke edge) skips the test entirely — those fields are then
/// unused padding, same convention [`QuadAA::None`](crate::types::QuadAA::None)
/// uses CPU-side. `stroke_color` (#502 review round 2) is the border's own
/// color for a combined fill+stroke `Quad` — see
/// [`QuadAA::FillStroke`](crate::types::QuadAA::FillStroke) — unused padding
/// otherwise, same as `stroke_width`.
///
/// `opacity` (#267 review follow-up) is the active transform's opacity —
/// `1.0` for an untransformed vertex. It is deliberately carried as its own
/// field rather than pre-multiplied into `color`/`stroke_color`'s own alpha
/// here: `ui_triangles.wgsl`'s `aa_mode == 2.0` fill+stroke combine is
/// non-linear in its two input alphas, so scaling them independently before
/// compositing does not scale the composited result by the same factor —
/// see that shader's `VertexInput::opacity` doc for the exact repro. The
/// shader applies this to its own *final* composited alpha instead, which
/// is exact for every `aa_mode`.
#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
pub(crate) struct Vertex {
    position: [f32; 3],
    color: [f32; 4],
    local_pos: [f32; 2],
    rect_size: [f32; 2],
    corner_radii: [f32; 4],
    stroke_width: f32,
    stroke_color: [f32; 4],
    aa_mode: f32,
    opacity: f32,
}

impl Vertex {
    const ATTRIBUTES: [wgpu::VertexAttribute; 9] = wgpu::vertex_attr_array![
        0 => Float32x3,
        1 => Float32x4,
        2 => Float32x2,
        3 => Float32x2,
        4 => Float32x4,
        5 => Float32,
        6 => Float32x4,
        7 => Float32,
        8 => Float32,
    ];

    fn layout() -> wgpu::VertexBufferLayout<'static> {
        wgpu::VertexBufferLayout {
            array_stride: std::mem::size_of::<Self>() as wgpu::BufferAddress,
            step_mode: wgpu::VertexStepMode::Vertex,
            attributes: &Self::ATTRIBUTES,
        }
    }
}

/// Map `Scene`'s pixel-space triangles into NDC, linearizing each authored
/// sRGB-perceptual color to the linear space the intermediate framebuffer
/// composites in. Linearization is unconditional for either intermediate
/// storage format. See
/// [`Color::to_linear_rgba`](crate::types::Color::to_linear_rgba).
///
/// #496: also lowers each triangle's [`QuadAA`] into the SDF attributes
/// `fs_ui_triangles`/`fs_ui_triangles_encode_srgb` test against — `local_pos`
/// is computed per vertex (`local_point` relative to the SDF reference
/// rect's own origin), everything else is constant across a shape's
/// vertices.
/// `transform` (#267) is the composed rotation/scale/opacity active for
/// every triangle in `triangles` (`None` for an untransformed caller, same
/// as every pre-#267 call site) — the real GPU dispatchers' own case, one
/// shared value for a whole `RenderCommand` range, applied here to
/// `GuiTriangle::points`. A triangle tessellated by the ADR-0006 escape
/// hatch inside its *own* active transform scope (#267 review follow-up)
/// instead arrives with that transform already baked into `points` (see
/// that field's own doc) — `transform` here is `None` for that caller, so
/// `position_point` below is just `point`, unchanged. `local_pos` is
/// derived from `GuiTriangle::local_points`, never `points`, deliberately:
/// those feed the rounded-rect SDF anti-aliasing test, which must stay in
/// the shape's own local space regardless of how the shape is rotated/
/// scaled on screen — reading it from a rotated `points` instead would make
/// a rotated rounded corner's SDF test compare against the wrong local
/// coordinates. Rotation/scale is applied in logical-pixel space
/// (`transform.affine`), never in NDC — NDC's x/y axes are independently
/// rescaled by `width`/`height`, so rotating there would shear a
/// non-square viewport. Opacity is carried as its own `Vertex::opacity`
/// field, deliberately *not* pre-multiplied into `color`/`stroke_color`'s
/// own alpha here — `ui_triangles.wgsl`'s `aa_mode == 2.0` fill+stroke
/// combine is non-linear in its two input alphas, so scaling them
/// independently before compositing would not scale the composited result
/// by the same factor (see that shader's `VertexInput::opacity` doc for the
/// exact repro). The shader applies `opacity` to its own final composited
/// alpha instead, which is exact for every `aa_mode`.
pub(crate) fn gui_vertices(
    triangles: &[GuiTriangle],
    width: f32,
    height: f32,
    transform: Option<&crate::types::ActiveTransform>,
) -> Vec<Vertex> {
    let width = width.max(1.0);
    let height = height.max(1.0);
    let outer_opacity = transform.map_or(1.0, |t| t.opacity);
    triangles
        .iter()
        .flat_map(|triangle| {
            let color = triangle.color.to_linear_rgba();
            let aa = triangle.aa;
            // `triangle.opacity` (#267 review follow-up) is the ADR-0006
            // escape hatch's own per-triangle case, `1.0` for every
            // pre-#267 triangle and every real-GPU-dispatcher triangle —
            // composed with `outer_opacity` rather than replacing it, so
            // either source (or, in principle, both at once) lands
            // correctly on the final vertex.
            let opacity = triangle.opacity * outer_opacity;
            (0..3).map(move |i| {
                let point = triangle.points[i];
                let local_point = triangle.local_points[i];
                let (rect, radii, stroke_width, stroke_color, aa_mode) = match aa {
                    QuadAA::None => (None, CornerRadii::all(0.0), 0.0, [0.0; 4], 0.0),
                    QuadAA::Fill { rect, radii } => (Some(rect), radii, 0.0, [0.0; 4], 1.0),
                    QuadAA::FillStroke {
                        rect,
                        radii,
                        stroke_color,
                        stroke_width,
                    } => (
                        Some(rect),
                        radii,
                        stroke_width,
                        stroke_color.to_linear_rgba(),
                        2.0,
                    ),
                };
                let local_pos = match rect {
                    Some(rect) => [local_point.x - rect.origin.x, local_point.y - rect.origin.y],
                    None => [0.0, 0.0],
                };
                let rect_size = match rect {
                    Some(rect) => [rect.size.width, rect.size.height],
                    None => [0.0, 0.0],
                };
                // Rotate/scale *only* the position that feeds NDC — never
                // `local_pos`/`rect_size` above, which must stay in the
                // shape's own unrotated local space (see this function's
                // own doc comment).
                let position_point = match transform {
                    Some(t) => t.affine.apply(point),
                    None => point,
                };
                Vertex {
                    position: [
                        (position_point.x / width) * 2.0 - 1.0,
                        1.0 - (position_point.y / height) * 2.0,
                        0.0,
                    ],
                    color,
                    local_pos,
                    rect_size,
                    corner_radii: [
                        radii.top_left,
                        radii.top_right,
                        radii.bottom_right,
                        radii.bottom_left,
                    ],
                    stroke_width,
                    stroke_color,
                    aa_mode,
                    opacity,
                }
            })
        })
        .collect()
}

/// The authored backdrop color (sRGB, a designer-picked dark warm gray),
/// fully opaque — this crate's fixed, theme-independent native-window-chrome
/// literal, no longer used as any real default (#549 follow-up review: see
/// [`default_theme_surface`]/[`default_theme_clear_color`], the actual
/// un-overridden defaults now). Test-only from here on: [`clear_color`]
/// linearizes this once, proven correct by `clear_color_is_linearized_
/// backdrop`; `walker.rs`'s own `disabled_dim_uses_the_real_native_clear_
/// color_as_root_backdrop` reuses this as an arbitrary, clearly-different
/// literal to tell its two candidate backdrops apart.
#[cfg(all(test, not(target_arch = "wasm32")))]
pub(crate) fn native_clear_color() -> crate::types::Color {
    crate::types::Color::from_srgb(0.09, 0.08, 0.07)
}

/// [`native_clear_color`], linearized — test-only, see that function's own
/// doc comment.
#[cfg(all(test, not(target_arch = "wasm32")))]
fn clear_color() -> wgpu::Color {
    let [r, g, b, a] = native_clear_color().to_linear_rgba();
    wgpu::Color {
        r: r as f64,
        g: g as f64,
        b: b as f64,
        a: a as f64,
    }
}

/// [`Renderer`]'s own `clear_color` field's (and
/// [`super::capture::capture_scene_rgba_with_slug_weights`]'s own `None`
/// fallback's) un-overridden default, sRGB and forced opaque: the library
/// default theme's own `tokens.surface` — *not* `clear_color`/
/// `native_clear_color`'s unrelated, theme-independent literal. A
/// `Renderer`/offscreen-capture consumer who renders default-themed content
/// and never overrides this must still get a backdrop that matches what
/// that content actually paints against.
#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn default_theme_surface() -> crate::types::Color {
    crate::types::Color {
        a: 1.0,
        ..crate::theme::WgpuTheme::default().tokens.surface
    }
}

/// [`default_theme_surface`], linearized for the linear intermediate — the
/// counterpart `clear_color` is for `native_clear_color`.
#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn default_theme_clear_color() -> wgpu::Color {
    let [r, g, b, a] = default_theme_surface().to_linear_rgba();
    wgpu::Color {
        r: r as f64,
        g: g as f64,
        b: b as f64,
        a: a as f64,
    }
}

/// CPU-stage render-input counts for a scene: how many `Primitive`s it
/// holds, how many `GuiTriangle`s they tessellate into, and how many GPU
/// `Vertex`es those triangles map to. This is the displayless proxy the
/// #93 regression tests assert on — "render input would draw" without a
/// GPU surface or display server. It deliberately re-runs the same
/// `tessellate_scene_with_text` → `gui_vertices` pipeline `render` drives,
/// so a future tessellation/vertex regression trips the count assertions.
#[cfg(test)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct RenderInputCounts {
    primitives: usize,
    triangles: usize,
    vertices: usize,
}

#[cfg(test)]
fn render_input_counts(
    scene: &Scene,
    text_system: &dyn TextSystem,
    width: f32,
    height: f32,
) -> RenderInputCounts {
    let triangles = crate::tessellate_scene_with_text(scene, text_system);
    let vertices = gui_vertices(&triangles, width, height, None);
    RenderInputCounts {
        primitives: scene.primitives.len(),
        triangles: triangles.len(),
        vertices: vertices.len(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use mikui_text::BitmapTextSystem;

    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn layer_validation_rejects_both_backdrops_after_same_length_edits() {
        use crate::types::{Color, Point, Primitive, Quad, Shadow, Size};

        let rect = Rect::new(Point::new(0.0, 0.0), Size::new(10.0, 10.0));
        let corner_radii = CornerRadii::all(2.0);
        let backdrop = Backdrop {
            rect,
            corner_radii,
            blur_radius: 8.0,
            tint: Color::TRANSPARENT,
        };
        let shadow = Shadow {
            rect,
            corner_radii,
            blur_radius: 4.0,
            spread: 0.0,
            color: Color::rgb(0.0, 0.0, 0.0),
            offset_x: 0.0,
            offset_y: 1.0,
        };
        let quad = Quad {
            rect,
            fill: Color::rgb(1.0, 1.0, 1.0),
            corner_radii,
            stroke: None,
        };

        for primitive in [
            Primitive::Backdrop(backdrop),
            Primitive::BackdropWithShadow { backdrop, shadow },
        ] {
            let mut scene = Scene::new(Size::new(100.0, 100.0));
            scene.quad(quad);
            scene.push_layer(rect);
            scene.pop_layer();
            scene.push(primitive.clone()); // Cache the closed span.
            validate_layer_primitives(&scene.primitives).unwrap();
            scene.primitives.truncate(3);

            // Rewrite the scanned prefix in place, keeping its length.
            scene.primitives.swap(0, 1);
            scene.primitives[2] = Primitive::Quad(quad);
            scene.push(primitive);
            // Balance the markers so only the backdrop's placement is invalid.
            scene.primitives.push(Primitive::PopLayer);

            let error = validate_layer_primitives(&scene.primitives).unwrap_err();
            assert!(matches!(
                error,
                MikuiError::Rendering(message)
                    if message.contains("scene primitive 3") && message.contains("open PushLayer")
            ));
        }
    }

    #[cfg(feature = "slug")]
    #[test]
    fn scene_slug_glyphs_collects_only_slug_primitives_in_order() {
        use mikui_vector::Vec2;
        use mikui_vector2d_wgpu::{FillRule, GlyphBounds, PlacedSlugGlyph, SlugCurve, SlugGlyph};
        use std::sync::Arc;

        let make = |color: [f32; 4]| PlacedSlugGlyph {
            blob: Arc::new(SlugGlyph {
                revision: 1,
                fill_rule: FillRule::NonZero,
                bounds: GlyphBounds {
                    x_min: 0.0,
                    y_min: 0.0,
                    x_max: 1.0,
                    y_max: 1.0,
                },
                curves: vec![SlugCurve {
                    p0: Vec2::new(0.0, 0.0),
                    p1: Vec2::new(1.0, 1.0),
                    p2: Vec2::new(1.0, 1.0),
                }],
                horizontal_bands: Vec::new(),
                horizontal_curve_indices: Vec::new(),
                vertical_bands: Vec::new(),
                vertical_curve_indices: Vec::new(),
            }),
            origin_px: [0.0, 0.0],
            scale_px_per_unit: 1.0,
            color,
            cap_height_px: f32::INFINITY,
            snap_pen_x: false,
            snap_baseline: false,
            rotation: 0.0,
        };
        let g0 = make([1.0, 0.0, 0.0, 1.0]);
        let g1 = make([0.0, 1.0, 0.0, 1.0]);
        let quad = crate::Primitive::Quad(crate::Quad {
            rect: crate::Rect::new(crate::Point::new(0.0, 0.0), crate::Size::new(1.0, 1.0)),
            fill: crate::Color::rgba(1.0, 1.0, 1.0, 1.0),
            corner_radii: crate::CornerRadii::all(0.0),
            stroke: None,
        });
        // Interleaved with a non-Slug primitive: the seam returns exactly the
        // Slug glyphs, in scene order, and nothing else (regression guard
        // against the lane being silently re-stubbed to empty).
        let prims = vec![
            crate::Primitive::SlugGlyph(g0.clone()),
            quad,
            crate::Primitive::SlugGlyph(g1.clone()),
        ];
        assert_eq!(scene_slug_glyphs(&prims, None), vec![g0, g1]);
    }

    #[cfg(feature = "slug")]
    #[test]
    fn scene_slug_glyphs_opacity_multiplies_the_linearized_alpha() {
        // #267 review follow-up: opacity is a plain CPU-side alpha
        // multiply on the color this seam already linearizes, applied
        // *after* linearization (alpha itself is never gamma-encoded, so
        // there is nothing to linearize about it).
        use mikui_vector::Vec2;
        use mikui_vector2d_wgpu::{FillRule, GlyphBounds, PlacedSlugGlyph, SlugCurve, SlugGlyph};
        use std::sync::Arc;

        let glyph = PlacedSlugGlyph {
            blob: Arc::new(SlugGlyph {
                revision: 1,
                fill_rule: FillRule::NonZero,
                bounds: GlyphBounds {
                    x_min: 0.0,
                    y_min: 0.0,
                    x_max: 1.0,
                    y_max: 1.0,
                },
                curves: vec![SlugCurve {
                    p0: Vec2::new(0.0, 0.0),
                    p1: Vec2::new(1.0, 1.0),
                    p2: Vec2::new(1.0, 1.0),
                }],
                horizontal_bands: Vec::new(),
                horizontal_curve_indices: Vec::new(),
                vertical_bands: Vec::new(),
                vertical_curve_indices: Vec::new(),
            }),
            origin_px: [0.0, 0.0],
            scale_px_per_unit: 1.0,
            color: [1.0, 0.0, 0.0, 0.8],
            cap_height_px: f32::INFINITY,
            snap_pen_x: false,
            snap_baseline: false,
            rotation: 0.0,
        };
        let prims = vec![crate::Primitive::SlugGlyph(glyph)];
        let half_opacity = crate::types::ActiveTransform {
            affine: crate::types::Affine2::IDENTITY,
            opacity: 0.5,
        };
        let full = scene_slug_glyphs(&prims, None);
        let half = scene_slug_glyphs(&prims, Some(&half_opacity));
        assert_eq!(full[0].color[3], 0.8);
        assert!((half[0].color[3] - 0.4).abs() < 1e-6);
        // RGB untouched by opacity.
        assert_eq!(full[0].color[0], half[0].color[0]);
    }

    #[cfg(feature = "slug")]
    fn test_vector_path(fill_color: f32) -> crate::PlacedVectorPath {
        use mikui_vector2d_wgpu::{Bounds, FillRule, PathCommand, Vec2, VectorPath};
        use std::sync::Arc;

        crate::PlacedVectorPath {
            path: Arc::new(VectorPath::new(
                vec![
                    PathCommand::MoveTo(Vec2::new(0.0, 0.0)),
                    PathCommand::LineTo(Vec2::new(1.0, 0.0)),
                    PathCommand::Close,
                ],
                FillRule::NonZero,
                Bounds::new(Vec2::ZERO, Vec2::ZERO),
            )),
            stroke: None,
            stroke_color: crate::Color::rgba(0.0, 0.0, 0.0, 1.0),
            fill_color: Some(crate::Color::rgba(fill_color, fill_color, fill_color, 1.0)),
            origin_px: [0.0, 0.0],
            scale_px_per_unit: 1.0,
        }
    }

    #[cfg(feature = "slug")]
    #[test]
    fn scene_vector_paths_collects_only_vector_path_primitives_in_order() {
        // Interleaved with a non-VectorPath primitive: the seam returns
        // exactly the vector paths, in scene order, and nothing else — the
        // same regression guard `scene_slug_glyphs`'s test above provides,
        // parallel for the #139 lane. A pure round-trip: no color conversion
        // happens here (that's `vector_path_paints`'s job).
        let p0 = test_vector_path(0.0);
        let p1 = test_vector_path(1.0);
        let quad = crate::Primitive::Quad(crate::Quad {
            rect: crate::Rect::new(crate::Point::new(0.0, 0.0), crate::Size::new(1.0, 1.0)),
            fill: crate::Color::rgba(1.0, 1.0, 1.0, 1.0),
            corner_radii: crate::CornerRadii::all(0.0),
            stroke: None,
        });
        let prims = vec![
            crate::Primitive::VectorPath(p0.clone()),
            quad,
            crate::Primitive::VectorPath(p1.clone()),
        ];
        assert_eq!(scene_vector_paths(&prims), vec![(&p0, None), (&p1, None)]);
    }

    #[cfg(feature = "slug")]
    #[test]
    fn vector_path_paints_orders_fill_before_stroke_per_primitive_and_linearizes_color() {
        use mikui_vector2d_wgpu::{LineCap, LineJoin, Stroke};

        // Primitive A carries both a fill and a stroke; primitive B is
        // fill-only. The ordered output must be [A.fill, A.stroke, B.fill] —
        // fill-before-stroke within a primitive, primitives in scene order —
        // never [A.fill, B.fill, A.stroke] (`prepare_paths`'s
        // fills-then-strokes grouping, which this function exists to avoid).
        let fill_and_stroke = crate::PlacedVectorPath {
            stroke: Some(Stroke {
                width_px: 4.0,
                cap: LineCap::Round,
                join: LineJoin::Round,
                dash: None,
            }),
            stroke_color: crate::Color::rgba(0.5, 0.5, 0.5, 1.0),
            ..test_vector_path(0.5)
        };
        let fill_only = test_vector_path(1.0);

        let (paints, _) = vector_path_paints(&[(&fill_and_stroke, None), (&fill_only, None)], None);
        assert_eq!(
            paints.len(),
            3,
            "fill+stroke primitive emits 2 paints, fill-only emits 1"
        );
        assert!(
            matches!(paints[0], PathPaint::Fill(_)),
            "primitive A's fill must come first"
        );
        assert!(
            matches!(paints[1], PathPaint::Stroke(_)),
            "primitive A's stroke must come right after its own fill"
        );
        assert!(
            matches!(paints[2], PathPaint::Fill(_)),
            "primitive B's fill must come last, not grouped with A's fill"
        );

        // sRGB 0.5 linearizes to ~0.214 (the canonical mid-gray value, same
        // constant `Color::to_linear_rgba`'s own unit test asserts) — proves
        // the render boundary actually converts, not just passes through.
        let PathPaint::Fill(fill) = &paints[0] else {
            unreachable!()
        };
        assert!((fill.color[0] - 0.214_041_14).abs() < 1e-5);
        let PathPaint::Stroke(stroke) = &paints[1] else {
            unreachable!()
        };
        assert!((stroke.color[0] - 0.214_041_14).abs() < 1e-5);
        // `stroke` passes through unchanged — width/caps/joins are not
        // reinterpreted at this seam.
        assert_eq!(stroke.stroke.width_px, 4.0);
        assert_eq!(stroke.stroke.cap, LineCap::Round);
        assert_eq!(stroke.stroke.join, LineJoin::Round);
    }

    #[cfg(feature = "slug")]
    #[test]
    fn vector_path_paints_skips_items_with_neither_fill_nor_stroke() {
        let nothing = crate::PlacedVectorPath {
            fill_color: None,
            stroke: None,
            ..test_vector_path(1.0)
        };
        assert!(vector_path_paints(&[(&nothing, None)], None).0.is_empty());
    }

    #[cfg(feature = "slug")]
    #[test]
    fn vector_path_paints_opacity_multiplies_fill_and_stroke_alpha() {
        use mikui_vector2d_wgpu::{LineCap, LineJoin, Stroke};

        let fill_and_stroke = crate::PlacedVectorPath {
            stroke: Some(Stroke {
                width_px: 4.0,
                cap: LineCap::Round,
                join: LineJoin::Round,
                dash: None,
            }),
            stroke_color: crate::Color::rgba(0.0, 0.0, 0.0, 1.0),
            ..test_vector_path(1.0)
        };
        let half_opacity = crate::types::ActiveTransform {
            affine: crate::types::Affine2::IDENTITY,
            opacity: 0.5,
        };
        let (full, _) = vector_path_paints(&[(&fill_and_stroke, None)], None);
        let (half, _) = vector_path_paints(&[(&fill_and_stroke, None)], Some(&half_opacity));
        let PathPaint::Fill(full_fill) = &full[0] else {
            unreachable!()
        };
        let PathPaint::Fill(half_fill) = &half[0] else {
            unreachable!()
        };
        assert!((half_fill.color[3] - full_fill.color[3] * 0.5).abs() < 1e-6);
        let PathPaint::Stroke(full_stroke) = &full[1] else {
            unreachable!()
        };
        let PathPaint::Stroke(half_stroke) = &half[1] else {
            unreachable!()
        };
        assert!((half_stroke.color[3] - full_stroke.color[3] * 0.5).abs() < 1e-6);
    }

    /// Replicates the *un-rotated* forward placement
    /// `encode_vector_path`/`pack` apply to a path-local point: `path.transform`
    /// first (local, y-up), then a uniform scale + y-flip + translate into
    /// screen pixels. Used by the rotation/scale regression tests below to
    /// independently check `vector_path_paints`'/`scene_slug_glyphs`' output
    /// against "transform the *already-placed* screen point directly" —
    /// the two must agree exactly for any active transform, since that is
    /// the whole point of folding the active transform into the placement.
    #[cfg(feature = "slug")]
    fn place_local_point(
        local: mikui_vector::Vec2,
        path_transform: mikui_vector::Affine2,
        origin_px: [f32; 2],
        scale_px_per_unit: f32,
    ) -> crate::types::Point {
        let p = path_transform.transform_point(local);
        crate::types::Point::new(
            origin_px[0] + p.x * scale_px_per_unit,
            origin_px[1] - p.y * scale_px_per_unit,
        )
    }

    #[cfg(feature = "slug")]
    #[test]
    fn vector_path_paints_rotation_and_scale_match_directly_transforming_the_placed_screen_point() {
        // A non-identity authored transform exercises composition with the
        // node's rotation, scale and pivot in screen space.
        use mikui_vector::{Affine2 as PathAffine, Vec2};

        let path_transform = PathAffine {
            a: 2.0,
            b: 0.0,
            c: 0.0,
            d: 2.0,
            tx: 3.0,
            ty: -1.0,
        };
        let placed = crate::PlacedVectorPath {
            stroke: None,
            stroke_color: crate::Color::rgba(0.0, 0.0, 0.0, 1.0),
            fill_color: Some(crate::Color::rgba(1.0, 1.0, 1.0, 1.0)),
            origin_px: [40.0, 120.0],
            scale_px_per_unit: 3.0,
            ..test_vector_path(1.0)
        };
        let mut placed = placed;
        std::sync::Arc::make_mut(&mut placed.path).transform = path_transform;

        let node = crate::types::ActiveTransform {
            affine: crate::types::Affine2::around_pivot(
                crate::types::Point::new(100.0, 50.0),
                std::f32::consts::FRAC_PI_2,
                1.5,
            ),
            opacity: 1.0,
        };

        let (paints, rotation) = vector_path_paints(&[(&placed, None)], Some(&node));
        let PathPaint::Fill(fill) = &paints[0] else {
            unreachable!("fixture has a fill_color")
        };

        for local in [
            Vec2::new(0.0, 0.0),
            Vec2::new(5.0, 0.0),
            Vec2::new(0.0, 7.0),
            Vec2::new(-2.0, 4.0),
        ] {
            let before = place_local_point(
                local,
                path_transform,
                placed.origin_px,
                placed.scale_px_per_unit,
            );
            let expected = node.affine.apply(before);
            assert_eq!(fill.path.transform, path_transform);
            let actual = crate::types::Affine2::around_pivot(
                crate::types::Point::new(fill.origin_px[0], fill.origin_px[1]),
                rotation,
                1.0,
            )
            .apply(place_local_point(
                local,
                fill.path.transform,
                fill.origin_px,
                fill.scale_px_per_unit,
            ));
            assert!(
                (actual.x - expected.x).abs() < 1e-3 && (actual.y - expected.y).abs() < 1e-3,
                "local {local:?}: expected {expected:?}, got {actual:?} \
                 (placing via vector_path_paints' own origin/scale/path.transform \
                 must land on the same screen point as directly transforming \
                 the already-placed point)"
            );
        }
    }

    #[cfg(feature = "slug")]
    #[test]
    fn vector_path_paints_skips_a_primitive_whose_combined_scale_collapses_to_zero() {
        // #267 P1 review follow-up repro: `set_scale(card, 0.0)` must make
        // the card's vector fill/border actually disappear, not stay fully
        // visible while only its shadow/bitmap children collapse.
        let placed = test_vector_path(1.0);
        let collapsed = crate::types::ActiveTransform {
            affine: crate::types::Affine2::around_pivot(
                crate::types::Point::new(0.0, 0.0),
                0.0,
                0.0,
            ),
            opacity: 1.0,
        };
        let (paints, _) = vector_path_paints(&[(&placed, None)], Some(&collapsed));
        assert!(paints.is_empty());
    }

    #[cfg(feature = "slug")]
    #[test]
    fn scene_slug_glyphs_rotation_and_scale_match_directly_transforming_the_placed_screen_point() {
        // Same regression contract as `vector_path_paints`' own version
        // above, for the Slug *text* lane — the review's other named repro
        // ("Slug text itself stays untransformed too").
        use mikui_vector::Vec2;
        use mikui_vector2d_wgpu::{FillRule, GlyphBounds, PlacedSlugGlyph, SlugCurve, SlugGlyph};
        use std::sync::Arc;

        let glyph = PlacedSlugGlyph {
            blob: Arc::new(SlugGlyph {
                revision: 1,
                fill_rule: FillRule::NonZero,
                bounds: GlyphBounds {
                    x_min: 0.0,
                    y_min: 0.0,
                    x_max: 1.0,
                    y_max: 1.0,
                },
                curves: vec![SlugCurve {
                    p0: Vec2::new(0.0, 0.0),
                    p1: Vec2::new(1.0, 1.0),
                    p2: Vec2::new(1.0, 1.0),
                }],
                horizontal_bands: Vec::new(),
                horizontal_curve_indices: Vec::new(),
                vertical_bands: Vec::new(),
                vertical_curve_indices: Vec::new(),
            }),
            origin_px: [40.0, 120.0],
            scale_px_per_unit: 3.0,
            color: [1.0, 1.0, 1.0, 1.0],
            cap_height_px: f32::INFINITY,
            snap_pen_x: false,
            snap_baseline: false,
            rotation: 0.0,
        };
        let prims = vec![crate::Primitive::SlugGlyph(glyph.clone())];
        let node = crate::types::ActiveTransform {
            affine: crate::types::Affine2::around_pivot(
                crate::types::Point::new(100.0, 50.0),
                std::f32::consts::FRAC_PI_2,
                1.5,
            ),
            opacity: 1.0,
        };
        let placed = scene_slug_glyphs(&prims, Some(&node));
        let identity = mikui_vector::Affine2::IDENTITY;

        for local in [
            Vec2::new(0.0, 0.0),
            Vec2::new(5.0, 0.0),
            Vec2::new(0.0, 7.0),
            Vec2::new(-2.0, 4.0),
        ] {
            let before =
                place_local_point(local, identity, glyph.origin_px, glyph.scale_px_per_unit);
            let expected = node.affine.apply(before);
            // A glyph has no `path.transform` to fold a rotation into — it
            // carries its own `rotation` field instead, applied by `pack`'s
            // own forward map: `screen = origin + scale * R(rotation) *
            // flip_y(local)` — rotation *after* the y-flip, unlike
            // `PlacedVectorPath::path.transform` (`place_local_point`'s
            // model above), which rotates *before* it. The two aren't
            // interchangeable: `vs_slug`'s inverse is derived against this
            // exact formula (see that function's own doc), so the
            // regression check here must match it, not reuse
            // `place_local_point`.
            let (sin, cos) = placed[0].rotation.sin_cos();
            let flipped = (local.x, -local.y);
            let rotated = (
                cos * flipped.0 - sin * flipped.1,
                sin * flipped.0 + cos * flipped.1,
            );
            let actual = crate::types::Point::new(
                placed[0].origin_px[0] + placed[0].scale_px_per_unit * rotated.0,
                placed[0].origin_px[1] + placed[0].scale_px_per_unit * rotated.1,
            );
            assert!(
                (actual.x - expected.x).abs() < 1e-3 && (actual.y - expected.y).abs() < 1e-3,
                "local {local:?}: expected {expected:?}, got {actual:?}"
            );
        }
    }

    #[cfg(feature = "slug")]
    #[test]
    fn scene_slug_glyphs_skips_a_glyph_whose_combined_scale_collapses_to_zero() {
        use mikui_vector::Vec2;
        use mikui_vector2d_wgpu::{FillRule, GlyphBounds, PlacedSlugGlyph, SlugCurve, SlugGlyph};
        use std::sync::Arc;

        let glyph = PlacedSlugGlyph {
            blob: Arc::new(SlugGlyph {
                revision: 1,
                fill_rule: FillRule::NonZero,
                bounds: GlyphBounds {
                    x_min: 0.0,
                    y_min: 0.0,
                    x_max: 1.0,
                    y_max: 1.0,
                },
                curves: vec![SlugCurve {
                    p0: Vec2::new(0.0, 0.0),
                    p1: Vec2::new(1.0, 1.0),
                    p2: Vec2::new(1.0, 1.0),
                }],
                horizontal_bands: Vec::new(),
                horizontal_curve_indices: Vec::new(),
                vertical_bands: Vec::new(),
                vertical_curve_indices: Vec::new(),
            }),
            origin_px: [0.0, 0.0],
            scale_px_per_unit: 1.0,
            color: [1.0, 1.0, 1.0, 1.0],
            cap_height_px: f32::INFINITY,
            snap_pen_x: false,
            snap_baseline: false,
            rotation: 0.0,
        };
        let prims = vec![crate::Primitive::SlugGlyph(glyph)];
        let collapsed = crate::types::ActiveTransform {
            affine: crate::types::Affine2::around_pivot(
                crate::types::Point::new(0.0, 0.0),
                0.0,
                0.0,
            ),
            opacity: 1.0,
        };
        assert!(scene_slug_glyphs(&prims, Some(&collapsed)).is_empty());
    }

    #[test]
    fn msaa_pref_is_four_with_graceful_degradation() {
        assert_eq!(MSAA_SAMPLE_COUNT_PREF, 4);
        assert_eq!(
            pick_sample_count(
                wgpu::TextureFormatFeatureFlags::MULTISAMPLE_X4,
                MSAA_SAMPLE_COUNT_PREF,
                true,
            ),
            4
        );
        assert_eq!(
            pick_sample_count(
                wgpu::TextureFormatFeatureFlags::empty(),
                MSAA_SAMPLE_COUNT_PREF,
                true,
            ),
            1
        );
    }

    #[test]
    fn opaque_intermediate_preserves_samples_and_falls_back_on_missing_capabilities() {
        use wgpu::{
            Backend, CompositeAlphaMode, SurfaceColorSpace, TextureFormat,
            TextureFormatFeatureFlags as Flags, TextureUsages as Usage,
        };

        let config = wgpu::SurfaceConfiguration {
            usage: Usage::RENDER_ATTACHMENT,
            format: TextureFormat::Bgra8UnormSrgb,
            color_space: SurfaceColorSpace::Auto,
            width: 64,
            height: 64,
            present_mode: wgpu::PresentMode::Fifo,
            alpha_mode: CompositeAlphaMode::Opaque,
            view_formats: vec![],
            desired_maximum_frame_latency: 2,
        };
        let features =
            OPAQUE_INTERMEDIATE_FORMAT.guaranteed_format_features(wgpu::Features::empty());
        for format in [
            TextureFormat::Bgra8Unorm,
            TextureFormat::Bgra8UnormSrgb,
            TextureFormat::Rgba8Unorm,
            TextureFormat::Rgba8UnormSrgb,
        ] {
            let config = wgpu::SurfaceConfiguration {
                format,
                ..config.clone()
            };
            for (backend, samples, expected) in [
                (Backend::Metal, 1, OPAQUE_INTERMEDIATE_FORMAT),
                (Backend::Metal, 4, OPAQUE_INTERMEDIATE_FORMAT),
                (Backend::Vulkan, 1, OPAQUE_INTERMEDIATE_FORMAT),
                (Backend::Vulkan, 4, INTERMEDIATE_FORMAT),
                (Backend::Dx12, 4, INTERMEDIATE_FORMAT),
                (Backend::Gl, 4, INTERMEDIATE_FORMAT),
            ] {
                assert_eq!(
                    pick_intermediate_format(&config, false, backend, samples, features),
                    expected,
                    "{format:?} on {backend:?} at {samples}x"
                );
                // Preserve the transparent request's path even when the
                // surface itself fell back to the opaque alpha mode.
                assert_eq!(
                    pick_intermediate_format(&config, true, backend, samples, features),
                    INTERMEDIATE_FORMAT
                );
            }
        }
        for config in [
            wgpu::SurfaceConfiguration {
                alpha_mode: CompositeAlphaMode::Auto,
                ..config.clone()
            },
            wgpu::SurfaceConfiguration {
                alpha_mode: CompositeAlphaMode::PreMultiplied,
                ..config.clone()
            },
            wgpu::SurfaceConfiguration {
                color_space: SurfaceColorSpace::DisplayP3,
                ..config.clone()
            },
            wgpu::SurfaceConfiguration {
                format: TextureFormat::Rgba16Float,
                ..config.clone()
            },
        ] {
            assert_eq!(
                pick_intermediate_format(&config, false, Backend::Metal, 1, features),
                INTERMEDIATE_FORMAT
            );
        }
        for usage in [
            Usage::RENDER_ATTACHMENT,
            Usage::TEXTURE_BINDING,
            Usage::COPY_SRC,
            Usage::COPY_DST,
        ] {
            let incomplete = wgpu::TextureFormatFeatures {
                allowed_usages: features.allowed_usages - usage,
                ..features
            };
            assert_eq!(
                pick_intermediate_format(&config, false, Backend::Metal, 1, incomplete),
                INTERMEDIATE_FORMAT
            );
        }
        for flag in [
            Flags::BLENDABLE,
            Flags::FILTERABLE,
            Flags::MULTISAMPLE_X4,
            Flags::MULTISAMPLE_RESOLVE,
        ] {
            let incomplete = wgpu::TextureFormatFeatures {
                flags: features.flags - flag,
                ..features
            };
            assert_eq!(
                pick_intermediate_format(&config, false, Backend::Metal, 4, incomplete),
                INTERMEDIATE_FORMAT
            );
        }
        let single_sample = wgpu::TextureFormatFeatures {
            flags: features.flags - (Flags::MULTISAMPLE_X4 | Flags::MULTISAMPLE_RESOLVE),
            ..features
        };
        // A downlevel adapter without per-sample shading already runs at 1x.
        let samples = pick_sample_count(features.flags, MSAA_SAMPLE_COUNT_PREF, false);
        assert_eq!(samples, 1);
        assert_eq!(
            pick_intermediate_format(&config, false, Backend::Vulkan, samples, single_sample),
            OPAQUE_INTERMEDIATE_FORMAT
        );
    }

    fn test_backdrop_lane(clip: Option<PhysEdges>) -> LaneDraw {
        LaneDraw::Backdrop {
            backdrop: Backdrop {
                rect: Rect::new(crate::Point::new(0.0, 0.0), crate::Size::new(10.0, 10.0)),
                corner_radii: CornerRadii::all(0.0),
                blur_radius: 4.0,
                tint: crate::Color::rgba(0.0, 0.0, 0.0, 0.0),
            },
            clip,
            mask: empty_clip_mask(),
            shadow: None,
            transform: None,
            coverage_scale_y: None,
        }
    }

    #[test]
    fn pass_segments_skip_lane_boundaries() {
        let rect = Rect::new(crate::Point::new(0.0, 0.0), crate::Size::new(10.0, 10.0));
        assert!(test_backdrop_lane(None).draw_clip().is_none());
        assert!(LaneDraw::PushLayer(rect, 0.5, None).draw_clip().is_none());
        assert!(LaneDraw::PopLayer.draw_clip().is_none());
    }

    #[test]
    fn cull_offscreen_layers_and_backdrops_removes_a_push_layer_span_whose_scissor_is_empty() {
        // #533 review round 6, Finding 2: a widget entirely outside the
        // target (e.g. scrolled off-screen) must be dropped — markers and
        // children both — not merely left for the dispatch loop to notice
        // after already paying for the layer render.
        let offscreen_rect = Rect::new(
            crate::Point::new(10_000.0, 10_000.0),
            crate::Size::new(50.0, 50.0),
        );
        let lane_draws = vec![
            LaneDraw::PushLayer(offscreen_rect, 0.5, None),
            test_backdrop_lane(None),
            LaneDraw::PopLayer,
        ];
        let culled = cull_offscreen_layers_and_backdrops(lane_draws, 1.0, 1.0, 100, 100);
        assert!(
            culled.is_empty(),
            "an off-screen PushLayer span's markers and children must all be dropped"
        );
    }

    #[test]
    fn cull_offscreen_layers_and_backdrops_keeps_an_onscreen_push_layer_span_untouched() {
        let onscreen_rect = Rect::new(crate::Point::new(10.0, 10.0), crate::Size::new(20.0, 20.0));
        let lane_draws = vec![
            LaneDraw::PushLayer(onscreen_rect, 0.5, None),
            test_backdrop_lane(None),
            LaneDraw::PopLayer,
        ];
        let original_len = lane_draws.len();
        let culled = cull_offscreen_layers_and_backdrops(lane_draws, 1.0, 1.0, 100, 100);
        assert_eq!(
            culled.len(),
            original_len,
            "an on-screen PushLayer span (and its children, untouched) must survive whole"
        );
    }

    #[test]
    fn cull_offscreen_layers_and_backdrops_removes_a_standalone_backdrop_whose_scissor_is_empty() {
        // Not inside any layer span — #533 review round 6's "same class"
        // sweep: the plain `Backdrop` lane has the identical shape (flush,
        // then check a scissor before the expensive composite), so it is
        // culled by the exact same pass rather than left as a separate,
        // unculled special case.
        let lane_draws = vec![test_backdrop_lane(Some(PhysEdges::EMPTY))];
        let culled = cull_offscreen_layers_and_backdrops(lane_draws, 1.0, 1.0, 100, 100);
        assert!(
            culled.is_empty(),
            "a Backdrop whose own clip has already narrowed to nothing must be dropped"
        );
    }

    #[test]
    fn cull_offscreen_layers_and_backdrops_preserves_order_of_surviving_entries() {
        let offscreen_rect = Rect::new(
            crate::Point::new(10_000.0, 10_000.0),
            crate::Size::new(50.0, 50.0),
        );
        let onscreen_rect = Rect::new(crate::Point::new(5.0, 5.0), crate::Size::new(10.0, 10.0));
        let lane_draws = vec![
            test_backdrop_lane(None), // kept (clip None → full target)
            LaneDraw::PushLayer(offscreen_rect, 0.5, None), // dropped
            LaneDraw::PopLayer,
            LaneDraw::PushLayer(onscreen_rect, 0.5, None), // kept
            LaneDraw::PopLayer,
            test_backdrop_lane(Some(PhysEdges::EMPTY)), // dropped
        ];
        let culled = cull_offscreen_layers_and_backdrops(lane_draws, 1.0, 1.0, 100, 100);
        assert_eq!(
            culled.len(),
            3,
            "exactly the two kept markers + one kept Backdrop"
        );
        assert!(matches!(culled[0], LaneDraw::Backdrop { clip: None, .. }));
        assert!(matches!(culled[1], LaneDraw::PushLayer(_, _, None)));
        assert!(matches!(culled[2], LaneDraw::PopLayer));
    }

    #[test]
    fn render_input_counts_native_window_quad_is_non_empty() {
        // native-window's `with_scene` quad must reach the GPU stage as
        // non-empty triangles + vertices (#93 — empty here would mean a
        // tessellation regression, not the resize clobber).
        let mut scene = Scene::new(crate::Size::new(800.0, 600.0));
        scene.push(crate::Primitive::Quad(crate::Quad {
            rect: crate::Rect::new(
                crate::Point::new(200.0, 150.0),
                crate::Size::new(400.0, 300.0),
            ),
            fill: crate::Color::rgba(0.42, 0.66, 0.84, 1.0),
            corner_radii: crate::CornerRadii::all(0.0),
            stroke: None,
        }));
        let counts = render_input_counts(&scene, &BitmapTextSystem::new(), 800.0, 600.0);
        assert_eq!(counts.primitives, 1);
        assert_eq!(counts.triangles, 2, "one quad → two triangles");
        assert_eq!(counts.vertices, 6, "two triangles → six vertices");
    }

    #[test]
    fn render_input_counts_empty_scene_is_zero() {
        let scene = Scene::new(crate::Size::new(800.0, 600.0));
        let counts = render_input_counts(&scene, &BitmapTextSystem::new(), 800.0, 600.0);
        assert_eq!(
            counts,
            RenderInputCounts {
                primitives: 0,
                triangles: 0,
                vertices: 0
            }
        );
    }

    #[test]
    fn sample_count_picks_preferred_when_color_format_supports_it() {
        let flags = wgpu::TextureFormatFeatureFlags::MULTISAMPLE_X4;
        assert_eq!(pick_sample_count(flags, 4, true), 4);
    }

    #[test]
    fn sample_count_falls_back_to_one_when_color_format_lacks_support() {
        let flags = wgpu::TextureFormatFeatureFlags::empty();
        assert_eq!(pick_sample_count(flags, 4, true), 1);
    }

    #[test]
    fn sample_count_returns_one_when_preferred_is_one_or_zero() {
        let flags = wgpu::TextureFormatFeatureFlags::MULTISAMPLE_X4;
        assert_eq!(pick_sample_count(flags, 1, true), 1);
        assert_eq!(pick_sample_count(flags, 0, true), 1);
    }

    #[test]
    fn sample_count_falls_back_when_preferred_is_unsupported_higher_count() {
        let flags = wgpu::TextureFormatFeatureFlags::MULTISAMPLE_X4;
        assert_eq!(pick_sample_count(flags, 8, true), 1);
    }

    #[test]
    fn sample_count_falls_back_to_one_when_adapter_lacks_per_sample_shading() {
        // #533 review round 6: even a color format that happily advertises
        // 4x MSAA must not get it if the adapter can't run
        // `disabled_layer_msaa.wgsl`'s `@builtin(sample_index)` entry
        // points — creating that shader module at all would fail on such
        // an adapter (see `pick_sample_count`'s own doc for why the whole
        // renderer degrades, not just the disabled-layer compositor).
        let flags = wgpu::TextureFormatFeatureFlags::MULTISAMPLE_X4;
        assert_eq!(pick_sample_count(flags, 4, false), 1);
    }

    #[test]
    fn gui_vertices_map_pixel_to_ndc() {
        let triangle = GuiTriangle::solid(
            [
                crate::Point::new(0.0, 0.0),
                crate::Point::new(100.0, 0.0),
                crate::Point::new(0.0, 100.0),
            ],
            crate::Color::rgba(1.0, 0.0, 0.0, 1.0),
        );
        let vertices = gui_vertices(&[triangle], 100.0, 100.0, None);
        assert_eq!(vertices.len(), 3);
        // (0, 0) → (-1, 1, 0); (100, 0) → (1, 1, 0); (0, 100) → (-1, -1, 0).
        assert_eq!(vertices[0].position, [-1.0, 1.0, 0.0]);
        assert_eq!(vertices[1].position, [1.0, 1.0, 0.0]);
        assert_eq!(vertices[2].position, [-1.0, -1.0, 0.0]);
    }

    #[test]
    fn gui_vertices_project_against_logical_viewport_not_physical_surface() {
        // #97: project against the logical viewport (800×600), NOT the
        // physical surface (which on a 2× Retina display would be 1600×1200).
        // A logical x=200 must map to NDC -0.5 — i.e. (200/800)*2 - 1 — so the
        // primitive lands centered, not in the upper-left quadrant. The render
        // path now feeds `scene.viewport.{width,height}` (logical) here; this
        // test pins the math the call site depends on.
        let triangle = GuiTriangle::solid(
            [
                crate::Point::new(200.0, 0.0),
                crate::Point::new(200.0, 100.0),
                crate::Point::new(300.0, 0.0),
            ],
            crate::Color::rgba(1.0, 1.0, 1.0, 1.0),
        );
        let vertices = gui_vertices(&[triangle], 800.0, 600.0, None);
        // x=200 in a 800-wide logical viewport → (200/800)*2 - 1 = -0.5,
        // independent of the physical surface size.
        assert!((vertices[0].position[0] - (-0.5)).abs() < f32::EPSILON);
    }

    #[test]
    fn gui_vertices_guard_against_zero_dimensions() {
        // Real `Renderer::resize` already drops zero-size requests, but the
        // helper has to stay safe in case it's invoked with a stale config
        // mid-frame — division by zero would NaN every position.
        let triangle = GuiTriangle::solid(
            [
                crate::Point::new(10.0, 10.0),
                crate::Point::new(20.0, 10.0),
                crate::Point::new(10.0, 20.0),
            ],
            crate::Color::rgba(0.5, 0.5, 0.5, 1.0),
        );
        let vertices = gui_vertices(&[triangle], 0.0, 0.0, None);
        for v in vertices {
            assert!(v.position[0].is_finite());
            assert!(v.position[1].is_finite());
        }
    }

    // ---- #267: gui_vertices + an active transform ----

    #[test]
    fn gui_vertices_rotates_position_90_degrees_about_the_pivot() {
        // A 10×10 quad's single point at its own top-left corner (0, 0),
        // rotated 90° clockwise about the pivot (5, 5): (0, 0) is 5 units
        // "above" the pivot (smaller y, same x), which rotates to 5 units
        // to its "right" (larger x, same y) — i.e. (10, 0) — matching
        // `affine_around_pivot_rotates_90_degrees_clockwise` in
        // `types.rs`'s own tests.
        let triangle = GuiTriangle::solid(
            [
                crate::Point::new(0.0, 0.0),
                crate::Point::new(10.0, 0.0),
                crate::Point::new(0.0, 10.0),
            ],
            crate::Color::rgba(1.0, 0.0, 0.0, 1.0),
        );
        let transform = crate::types::ActiveTransform {
            affine: crate::types::Affine2::around_pivot(
                crate::Point::new(5.0, 5.0),
                std::f32::consts::FRAC_PI_2,
                1.0,
            ),
            opacity: 1.0,
        };
        let vertices = gui_vertices(&[triangle], 100.0, 100.0, Some(&transform));
        // (0, 0) rotates to (10, 0) → NDC (10/100)*2-1 = -0.8, 1-(0/100)*2 = 1.0.
        assert!((vertices[0].position[0] - (-0.8)).abs() < 1e-5);
        assert!((vertices[0].position[1] - 1.0).abs() < 1e-5);
    }

    #[test]
    fn gui_vertices_transform_leaves_local_pos_and_rect_size_untouched() {
        // The rounded-corner SDF (`local_pos`/`rect_size`) must stay in the
        // shape's own unrotated local space — only the final NDC-feeding
        // position rotates. Otherwise a rotated rounded rect would sample
        // the wrong point of its own corner SDF.
        let rect = Rect::new(
            crate::Point::new(0.0, 0.0),
            crate::types::Size::new(10.0, 10.0),
        );
        let triangle = GuiTriangle {
            points: [
                crate::Point::new(0.0, 0.0),
                crate::Point::new(10.0, 0.0),
                crate::Point::new(0.0, 10.0),
            ],
            local_points: [
                crate::Point::new(0.0, 0.0),
                crate::Point::new(10.0, 0.0),
                crate::Point::new(0.0, 10.0),
            ],
            color: crate::Color::rgba(1.0, 0.0, 0.0, 1.0),
            aa: crate::types::QuadAA::Fill {
                rect,
                radii: crate::types::CornerRadii::all(2.0),
            },
            opacity: 1.0,
        };
        let without = gui_vertices(&[triangle], 100.0, 100.0, None);
        let transform = crate::types::ActiveTransform {
            affine: crate::types::Affine2::around_pivot(
                crate::Point::new(5.0, 5.0),
                std::f32::consts::FRAC_PI_2,
                1.0,
            ),
            opacity: 1.0,
        };
        let with = gui_vertices(&[triangle], 100.0, 100.0, Some(&transform));
        for (a, b) in without.iter().zip(with.iter()) {
            assert_eq!(a.local_pos, b.local_pos);
            assert_eq!(a.rect_size, b.rect_size);
            assert_eq!(a.corner_radii, b.corner_radii);
        }
        // But the NDC-feeding position *did* change under the rotation.
        assert_ne!(without[0].position, with[0].position);
    }

    /// #533 review P1: a `PushLayer` marker's own `rect` must be mapped
    /// through the active `PushTransform` before it becomes the layer's
    /// composite scissor, exactly like every other geometry primitive
    /// already is — otherwise a scaled-up or rotated disabled widget gets
    /// clipped back down to its pre-transform footprint when the layer is
    /// composited back over the real backdrop.
    #[test]
    fn transform_layer_rect_scales_the_marker_rect_under_an_active_transform() {
        let rect = Rect::new(
            crate::Point::new(0.0, 0.0),
            crate::types::Size::new(10.0, 10.0),
        );
        // No active transform: unchanged, same as `marker.rect` was used
        // directly before this fix.
        assert_eq!(transform_layer_rect(rect, None), rect);

        // A 2x scale around the rect's own center must double its size —
        // under a pure scale `transform_rect_bounds` is exact, not an
        // approximation (see its own doc), so this is an exact assertion,
        // not a tolerance check.
        let transform = crate::types::ActiveTransform {
            affine: crate::types::Affine2::around_pivot(crate::Point::new(5.0, 5.0), 0.0, 2.0),
            opacity: 1.0,
        };
        let scaled = transform_layer_rect(rect, Some(&transform));
        assert!(
            (scaled.size.width - 20.0).abs() < 1e-4 && (scaled.size.height - 20.0).abs() < 1e-4,
            "a scaled-up disabled widget's layer rect must grow with it, not stay pinned to \
             its pre-transform size — got {scaled:?}"
        );
        let center_x = scaled.origin.x + scaled.size.width * 0.5;
        let center_y = scaled.origin.y + scaled.size.height * 0.5;
        assert!(
            (center_x - 5.0).abs() < 1e-4 && (center_y - 5.0).abs() < 1e-4,
            "scaling around the rect's own center must keep it centered in place — got \
             {scaled:?}"
        );
    }

    /// #533 review round 3: a flat, single `PushLayer`/.../`PopLayer` span
    /// — the only shape any real caller in this crate ever produces — must
    /// validate clean.
    #[test]
    fn validate_layer_primitives_accepts_a_flat_balanced_span() {
        let rect = Rect::new(
            crate::Point::new(0.0, 0.0),
            crate::types::Size::new(10.0, 10.0),
        );
        let primitives = vec![
            crate::types::Primitive::PushLayer(crate::types::DisabledLayerMarker {
                rect,
                opacity: 0.5,
            }),
            crate::types::Primitive::Quad(crate::Quad {
                rect,
                fill: crate::Color::rgba(0.0, 0.0, 0.0, 1.0),
                corner_radii: crate::CornerRadii::all(0.0),
                stroke: None,
            }),
            crate::types::Primitive::PopLayer,
        ];
        assert!(validate_layer_primitives(&primitives).is_ok());
    }

    /// A scene with no `PushLayer`/`PopLayer` at all (every ordinary
    /// enabled widget, and every disabled one without layer capability)
    /// must also validate clean — this is the overwhelmingly common case.
    #[test]
    fn validate_layer_primitives_accepts_a_scene_with_no_layers_at_all() {
        let rect = Rect::new(
            crate::Point::new(0.0, 0.0),
            crate::types::Size::new(10.0, 10.0),
        );
        let primitives = vec![crate::types::Primitive::Quad(crate::Quad {
            rect,
            fill: crate::Color::rgba(0.0, 0.0, 0.0, 1.0),
            corner_radii: crate::CornerRadii::all(0.0),
            stroke: None,
        })];
        assert!(validate_layer_primitives(&primitives).is_ok());
    }

    /// #533 review round 3's own repro: `push_layer`, `push_layer`, a
    /// quad, `pop_layer`, `pop_layer` must be rejected with a descriptive
    /// error *before* it ever reaches `Renderer::render`'s own dispatch
    /// loop — not panic via `unreachable!` once the inner `PushLayer`
    /// marker gets mistaken for the outer span's own first child and
    /// passed into `draw_pass_segment`.
    #[test]
    fn validate_layer_primitives_rejects_nested_push_layer() {
        let rect = Rect::new(
            crate::Point::new(0.0, 0.0),
            crate::types::Size::new(10.0, 10.0),
        );
        let primitives = vec![
            crate::types::Primitive::PushLayer(crate::types::DisabledLayerMarker {
                rect,
                opacity: 0.5,
            }),
            crate::types::Primitive::PushLayer(crate::types::DisabledLayerMarker {
                rect,
                opacity: 0.5,
            }),
            crate::types::Primitive::Quad(crate::Quad {
                rect,
                fill: crate::Color::rgba(0.0, 0.0, 0.0, 1.0),
                corner_radii: crate::CornerRadii::all(0.0),
                stroke: None,
            }),
            crate::types::Primitive::PopLayer,
            crate::types::Primitive::PopLayer,
        ];
        let err = validate_layer_primitives(&primitives)
            .expect_err("a nested PushLayer must be rejected, not accepted");
        assert!(
            err.to_string().contains("nested"),
            "error must describe the nesting violation — got {err}"
        );
    }

    #[test]
    fn validate_layer_primitives_rejects_both_backdrop_variants_inside_a_layer_span() {
        use crate::types::{DisabledLayerMarker, Primitive, Shadow};

        let rect = Rect::new(
            crate::Point::new(0.0, 0.0),
            crate::types::Size::new(10.0, 10.0),
        );
        let backdrop = Backdrop {
            rect,
            corner_radii: CornerRadii::all(0.0),
            blur_radius: 10.0,
            tint: crate::Color::rgba(0.0, 0.0, 0.0, 0.0),
        };
        let shadow = Shadow {
            rect,
            blur_radius: 4.0,
            spread: 0.0,
            color: crate::Color::rgba(0.0, 0.0, 0.0, 0.5),
            corner_radii: backdrop.corner_radii,
            offset_x: 0.0,
            offset_y: 1.0,
        };
        for primitive in [
            Primitive::Backdrop(backdrop),
            Primitive::BackdropWithShadow { backdrop, shadow },
        ] {
            assert!(validate_layer_primitives(std::slice::from_ref(&primitive)).is_ok());
            let err = validate_layer_primitives(&[
                Primitive::PushLayer(DisabledLayerMarker { rect, opacity: 0.5 }),
                primitive,
                Primitive::PopLayer,
            ])
            .expect_err("backdrop effects inside a layer span must be rejected");
            assert!(
                err.to_string().contains("backdrop-free"),
                "error must describe the backdrop-inside-layer violation — got {err}"
            );
        }
    }

    /// An unmatched `PushLayer` (scene ends before its own `PopLayer`) must
    /// also be rejected, rather than panicking the `.expect()` that used
    /// to look for one in `Renderer::render`'s own dispatch loop.
    #[test]
    fn validate_layer_primitives_rejects_an_unmatched_push_layer() {
        let rect = Rect::new(
            crate::Point::new(0.0, 0.0),
            crate::types::Size::new(10.0, 10.0),
        );
        let primitives = vec![crate::types::Primitive::PushLayer(
            crate::types::DisabledLayerMarker { rect, opacity: 0.5 },
        )];
        assert!(validate_layer_primitives(&primitives).is_err());
    }

    /// A stray `PopLayer` with nothing open must also be rejected.
    #[test]
    fn validate_layer_primitives_rejects_a_stray_pop_layer() {
        let primitives = vec![crate::types::Primitive::PopLayer];
        assert!(validate_layer_primitives(&primitives).is_err());
    }

    #[test]
    fn gui_vertices_opacity_sets_the_vertex_opacity_field_not_color_alpha() {
        // #267 review follow-up: opacity is carried as `Vertex::opacity`,
        // untouched by `gui_vertices` itself — `color`/`stroke_color` stay
        // exactly the triangle's own linearized colors regardless of
        // `transform.opacity`. `ui_triangles.wgsl` applies `opacity` to its
        // own *final* composited alpha (see that shader's
        // `VertexInput::opacity` doc for why: pre-multiplying `color.a`
        // and `stroke_color.a` independently is only exact for `aa_mode`
        // 0.0/1.0 — `aa_mode == 2.0`'s fill+stroke combine is non-linear in
        // its two input alphas, so scaling them before compositing would
        // not scale the composited result by the same factor).
        let triangle = GuiTriangle::solid(
            [
                crate::Point::new(0.0, 0.0),
                crate::Point::new(10.0, 0.0),
                crate::Point::new(0.0, 10.0),
            ],
            crate::Color::rgba(0.8, 0.4, 0.2, 1.0),
        );
        let transform = crate::types::ActiveTransform {
            affine: crate::types::Affine2::IDENTITY,
            opacity: 0.5,
        };
        let vertices = gui_vertices(&[triangle], 100.0, 100.0, Some(&transform));
        let plain = gui_vertices(&[triangle], 100.0, 100.0, None);
        assert_eq!(vertices[0].color, plain[0].color);
        assert_eq!(plain[0].opacity, 1.0);
        assert_eq!(vertices[0].opacity, 0.5);
    }

    #[test]
    fn gui_vertices_opacity_leaves_fill_stroke_colors_untouched_too() {
        // Same invariant as the test above, for a `QuadAA::FillStroke`
        // quad specifically — `stroke_color` must stay exactly as authored
        // (the shader, not this function, is what must zero the
        // composited result under `opacity: 0.0`; see
        // `gui_vertices_opacity_sets_the_vertex_opacity_field_not_color_alpha`'s
        // doc for why pre-scaling `stroke_color.a` here would be wrong).
        let triangle = GuiTriangle {
            points: [
                crate::Point::new(0.0, 0.0),
                crate::Point::new(10.0, 0.0),
                crate::Point::new(0.0, 10.0),
            ],
            local_points: [
                crate::Point::new(0.0, 0.0),
                crate::Point::new(10.0, 0.0),
                crate::Point::new(0.0, 10.0),
            ],
            color: crate::Color::rgba(0.8, 0.4, 0.2, 1.0),
            aa: QuadAA::FillStroke {
                rect: crate::Rect::new(crate::Point::new(0.0, 0.0), crate::Size::new(10.0, 10.0)),
                radii: crate::CornerRadii::all(0.0),
                stroke_color: crate::Color::rgba(0.1, 0.1, 0.1, 1.0),
                stroke_width: 2.0,
            },
            opacity: 1.0,
        };
        let transform = crate::types::ActiveTransform {
            affine: crate::types::Affine2::IDENTITY,
            opacity: 0.0,
        };
        let vertices = gui_vertices(&[triangle], 100.0, 100.0, Some(&transform));
        let plain = gui_vertices(&[triangle], 100.0, 100.0, None);
        assert_eq!(vertices[0].color, plain[0].color);
        assert_eq!(vertices[0].stroke_color, plain[0].stroke_color);
        assert_eq!(vertices[0].opacity, 0.0);
    }

    #[test]
    fn fill_stroke_opacity_composite_is_exact_only_when_applied_to_the_final_alpha() {
        // #267 review follow-up: a from-scratch Rust reimplementation of
        // `ui_triangles.wgsl`'s `quad_color` fill+stroke "stroke-over-fill,
        // in premultiplied space" combine, proving in a GPU-less unit test
        // (no `gpu-tests` adapter needed) exactly what the shader's own doc
        // comment claims — that pre-scaling each input alpha by `opacity`
        // independently produces the *wrong* final alpha for an opaque
        // stroke over an opaque fill, while post-scaling the composited
        // result is exact.
        fn composite_alpha(fill_a: f32, stroke_a: f32) -> f32 {
            // Fully inside the stroke ring (t = 1.0, coverage = 1.0): the
            // composite collapses to `stroke.a + fill.a * (1 - stroke.a)`.
            stroke_a + fill_a * (1.0 - stroke_a)
        }
        let fill_a = 1.0;
        let stroke_a = 1.0;
        let opacity = 0.5;

        // Wrong: scale each input alpha, then composite.
        let pre_scaled = composite_alpha(fill_a * opacity, stroke_a * opacity);
        assert!(
            (pre_scaled - 0.75).abs() < 1e-6,
            "pre-scaling reproduces the known-bad 0.75 (not 0.5) result"
        );

        // Right: composite first, then scale the result — what
        // `fs_ui_triangles`/`fs_ui_triangles_encode_srgb` actually do.
        let post_scaled = composite_alpha(fill_a, stroke_a) * opacity;
        assert!((post_scaled - 0.5).abs() < 1e-6);
    }

    #[test]
    fn scissor_rect_px_with_no_clip_covers_the_full_target() {
        assert_eq!(
            scissor_rect_px(None, 1.0, 1.0, 800, 600),
            Some((0, 0, 800, 600))
        );
    }

    #[test]
    fn scissor_rect_px_converts_logical_to_physical_pixels() {
        let clip = crate::Rect::new(crate::Point::new(10.0, 20.0), crate::Size::new(100.0, 50.0));
        assert_eq!(
            scissor_rect_px(Some(clip), 2.0, 2.0, 800, 600),
            Some((20, 40, 200, 100))
        );
    }

    #[test]
    fn scissor_rect_px_converts_each_axis_at_its_own_ratio() {
        // x and y must never be conflated — a clip's x-edges only ever
        // move with `device_pixel_ratio_x`, its y-edges only with
        // `device_pixel_ratio_y`, even when the two differ substantially.
        let clip = crate::Rect::new(crate::Point::new(10.0, 20.0), crate::Size::new(100.0, 50.0));
        assert_eq!(
            scissor_rect_px(Some(clip), 2.0, 3.0, 800, 600),
            Some((20, 60, 200, 150))
        );
    }

    #[test]
    fn scissor_rect_px_clamps_to_target_bounds() {
        // A clip that extends past the target's right/bottom edge, or
        // starts at a negative origin (#336's nested-ScrollArea case —
        // scrolling an inner one can translate its own box's clip rect
        // negative relative to the target), must clamp rather than
        // overflow or underflow.
        let past_edge = crate::Rect::new(
            crate::Point::new(700.0, 500.0),
            crate::Size::new(500.0, 500.0),
        );
        assert_eq!(
            scissor_rect_px(Some(past_edge), 1.0, 1.0, 800, 600),
            Some((700, 500, 100, 100))
        );

        let negative_origin = crate::Rect::new(
            crate::Point::new(-50.0, -50.0),
            crate::Size::new(100.0, 100.0),
        );
        assert_eq!(
            scissor_rect_px(Some(negative_origin), 1.0, 1.0, 800, 600),
            Some((0, 0, 50, 50))
        );
    }

    #[test]
    fn scissor_rect_px_returns_none_for_a_clip_entirely_outside_the_target() {
        let outside = crate::Rect::new(
            crate::Point::new(900.0, 900.0),
            crate::Size::new(50.0, 50.0),
        );
        assert_eq!(scissor_rect_px(Some(outside), 1.0, 1.0, 800, 600), None);
    }

    #[test]
    fn scissor_rect_stays_aligned_with_drawn_content_after_a_height_only_overflow() {
        // #374 review follow-up round 2's repro: a long page (1280x6000
        // CSS, devicePixelRatio 2) whose height alone would blow past a
        // representative 8192 `max_texture_dimension_2d`. Each axis's own
        // ratio (round 3 of this follow-up — see `scissor_rect_px`'s doc
        // comment) is computed exactly the way `render`/`render_into`
        // compute it: `target_dimension as f32 / viewport_dimension`, per
        // axis, never reused across axes.
        let css_width = 1280.0_f64;
        let css_height = 6000.0_f64;
        let dpr = 2.0_f64;
        let max_dim = 8192;
        let (physical_width, physical_height) =
            crate::types::clamped_physical_size(css_width, css_height, dpr, max_dim);
        assert_eq!(
            physical_height, max_dim,
            "height must actually hit the device limit for this repro to be meaningful"
        );

        let device_pixel_ratio_x = physical_width as f32 / css_width as f32;
        let device_pixel_ratio_y = physical_height as f32 / css_height as f32;
        let clip = crate::Rect::new(
            crate::Point::new(0.0, 4500.0),
            crate::Size::new(css_width as f32, 500.0),
        );
        let (_, scissor_y, _, _) = scissor_rect_px(
            Some(clip),
            device_pixel_ratio_x,
            device_pixel_ratio_y,
            physical_width,
            physical_height,
        )
        .expect("clip sits well within the (clamped) target bounds");

        let drawn_y = (4500.0 / css_height as f32) * physical_height as f32;
        assert!(
            (scissor_y as f32 - drawn_y).abs() <= 1.0,
            "scissor rect (y={scissor_y}) drifted from where content is \
             actually drawn (y={drawn_y})"
        );
    }

    #[test]
    fn scissor_rect_stays_aligned_after_a_height_overflow_despite_integer_rounding_drift() {
        // #374 review follow-up round 3's own repro: a narrower page
        // (390x6000 CSS, devicePixelRatio 2) against the same
        // representative 8192 limit. Unlike the round-2 repro above,
        // `clamped_physical_size`'s uniform *pre-rounding* scale factor
        // is identical on both axes here, but rounding each axis's
        // physical size to its own nearest integer independently still
        // leaves `physical_width / css_width` (≈1.3641) and
        // `physical_height / css_height` (≈1.3653) differing in their
        // fourth significant digit — if `scissor_rect_px` recovered one
        // scalar from the (rounded) width axis and reused it for y, a
        // clip at logical y=4500 would land at physical y≈6138, not the
        // 6144 the content is actually drawn at
        // (4500 / 6000 * 8192 = 6144.0 exactly). Passing each axis its
        // own ratio sidesteps the rounding entirely: y's own ratio is
        // physical_height / css_height, not a reconstruction from x.
        let css_width = 390.0_f64;
        let css_height = 6000.0_f64;
        let dpr = 2.0_f64;
        let max_dim = 8192;
        let (physical_width, physical_height) =
            crate::types::clamped_physical_size(css_width, css_height, dpr, max_dim);
        assert_eq!(physical_width, 532);
        assert_eq!(physical_height, max_dim);

        let device_pixel_ratio_x = physical_width as f32 / css_width as f32;
        let device_pixel_ratio_y = physical_height as f32 / css_height as f32;
        assert_ne!(
            device_pixel_ratio_x, device_pixel_ratio_y,
            "the repro depends on the two axes' rounded ratios actually diverging"
        );

        let clip = crate::Rect::new(
            crate::Point::new(0.0, 4500.0),
            crate::Size::new(css_width as f32, 500.0),
        );
        let (_, scissor_y, _, _) = scissor_rect_px(
            Some(clip),
            device_pixel_ratio_x,
            device_pixel_ratio_y,
            physical_width,
            physical_height,
        )
        .expect("clip sits well within the (clamped) target bounds");

        assert_eq!(
            scissor_y, 6144,
            "scissor rect must land exactly where content is drawn \
             (4500 / 6000 * 8192 = 6144), not drift to ~6138 from reusing \
             the width axis's rounded ratio for y"
        );
    }

    #[test]
    fn scissor_rect_px_returns_none_for_a_zero_area_clip() {
        let empty = crate::Rect::new(crate::Point::new(10.0, 10.0), crate::Size::new(0.0, 0.0));
        assert_eq!(scissor_rect_px(Some(empty), 1.0, 1.0, 800, 600), None);
    }

    #[test]
    fn scissor_rect_px_returns_none_for_a_zero_area_clip_at_a_fractional_physical_position() {
        // A zero-size rect at a fractional physical coordinate must not
        // round into a real 1px scissor box: floor(7.0 * 1.5) = 10 and
        // ceil(7.0 * 1.5) = 11 differ by one even though the rect itself
        // has no area. `Rect::intersect` genuinely produces zero-area
        // rects at arbitrary (non-integer-physical-pixel) positions for
        // disjoint nested clips, so this is a reachable case, not a
        // theoretical one.
        let empty_fractional =
            crate::Rect::new(crate::Point::new(7.0, 7.0), crate::Size::new(0.0, 0.0));
        assert_eq!(
            scissor_rect_px(Some(empty_fractional), 1.5, 1.5, 800, 600),
            None
        );
    }

    #[test]
    fn srgb_to_linear_matches_reference_for_known_components() {
        // 0 and 1 are fixed points; 0.5 should be ~0.214 in linear space.
        use crate::types::srgb_to_linear;
        assert!((srgb_to_linear(0.0)).abs() < f32::EPSILON);
        assert!((srgb_to_linear(1.0) - 1.0).abs() < 1e-6);
        let mid = srgb_to_linear(0.5);
        assert!((mid - 0.21404114).abs() < 1e-5);
    }

    #[test]
    fn gui_vertices_linearizes_authored_color_but_keeps_alpha() {
        // The intermediate framebuffer is linear, so `gui_vertices` must
        // linearize the authored sRGB color unconditionally (the old
        // target-format branch is gone). A 50%-alpha mid-gray discriminates:
        // sRGB-space blending (the pre-Sprint-8 bug) would leave 0.5 in the
        // color channels; correct linearization yields ~0.214, alpha stays 0.5.
        let triangle = GuiTriangle::solid(
            [
                crate::Point::new(0.0, 0.0),
                crate::Point::new(1.0, 0.0),
                crate::Point::new(0.0, 1.0),
            ],
            crate::Color::from_srgb_a(0.5, 0.5, 0.5, 0.5),
        );
        let vertices = gui_vertices(&[triangle], 1.0, 1.0, None);
        for v in &vertices {
            assert!((v.color[0] - 0.21404114).abs() < 1e-5);
            assert!((v.color[1] - 0.21404114).abs() < 1e-5);
            assert!((v.color[2] - 0.21404114).abs() < 1e-5);
            assert_eq!(v.color[3], 0.5, "alpha is a linear coverage weight");
        }
    }

    #[test]
    fn gui_vertices_disabled_aa_leaves_sdf_attributes_zeroed() {
        // #496: a plain triangle (`QuadAA::None` — text/icon/shadow/straight
        // quad edges) must not pick up stray SDF attributes that could flip
        // `ui_triangles.wgsl`'s coverage test on by accident.
        let triangle = GuiTriangle::solid(
            [
                crate::Point::new(0.0, 0.0),
                crate::Point::new(10.0, 0.0),
                crate::Point::new(0.0, 10.0),
            ],
            crate::Color::rgba(1.0, 1.0, 1.0, 1.0),
        );
        let vertices = gui_vertices(&[triangle], 100.0, 100.0, None);
        for v in &vertices {
            assert_eq!(v.aa_mode, 0.0, "a plain triangle must disable the SDF test");
            assert_eq!(v.local_pos, [0.0, 0.0]);
            assert_eq!(v.rect_size, [0.0, 0.0]);
            assert_eq!(v.corner_radii, [0.0, 0.0, 0.0, 0.0]);
            assert_eq!(v.stroke_width, 0.0);
        }
    }

    #[test]
    fn gui_vertices_fill_aa_carries_local_pos_relative_to_the_rect_origin() {
        // #496: `local_pos` must be `point - rect.origin` — the convention
        // `ui_triangles.wgsl`'s `quad_color` re-centers against `rect_size`
        // to get the box-relative coordinate the SDF test needs.
        let rect = crate::Rect::new(crate::Point::new(10.0, 20.0), crate::Size::new(40.0, 30.0));
        let radii = crate::CornerRadii::all(6.0);
        let triangle = GuiTriangle {
            points: [
                crate::Point::new(10.0, 20.0),
                crate::Point::new(50.0, 20.0),
                crate::Point::new(10.0, 50.0),
            ],
            local_points: [
                crate::Point::new(10.0, 20.0),
                crate::Point::new(50.0, 20.0),
                crate::Point::new(10.0, 50.0),
            ],
            color: crate::Color::rgba(1.0, 1.0, 1.0, 1.0),
            aa: QuadAA::Fill { rect, radii },
            opacity: 1.0,
        };
        let vertices = gui_vertices(&[triangle], 100.0, 100.0, None);

        assert_eq!(vertices[0].local_pos, [0.0, 0.0]);
        assert_eq!(vertices[1].local_pos, [40.0, 0.0]);
        assert_eq!(vertices[2].local_pos, [0.0, 30.0]);
        for v in &vertices {
            assert_eq!(v.aa_mode, 1.0, "fill mode must be tagged 1.0");
            assert_eq!(v.rect_size, [40.0, 30.0]);
            assert_eq!(v.corner_radii, [6.0, 6.0, 6.0, 6.0]);
            assert_eq!(v.stroke_width, 0.0, "fill mode carries no stroke width");
        }
    }

    #[test]
    fn gui_vertices_fill_stroke_aa_carries_the_outer_contour_width_and_stroke_color() {
        // #502 review round 2: `FillStroke`'s `rect`/`radii` are the quad's
        // own outer contour (unchanged by `width`) — the shader picks fill
        // vs. stroke color and tests outer coverage from these, not a
        // separately-clamped inner boundary. The fill color still travels
        // as `GuiTriangle::color`; `stroke_color` is the new, separate
        // vertex attribute carrying the border's own color.
        let rect = crate::Rect::new(crate::Point::new(0.0, 0.0), crate::Size::new(20.0, 20.0));
        let radii = crate::CornerRadii::all(4.0);
        let triangle = GuiTriangle {
            points: [
                crate::Point::new(0.0, 0.0),
                crate::Point::new(20.0, 0.0),
                crate::Point::new(0.0, 20.0),
            ],
            local_points: [
                crate::Point::new(0.0, 0.0),
                crate::Point::new(20.0, 0.0),
                crate::Point::new(0.0, 20.0),
            ],
            color: crate::Color::rgba(1.0, 1.0, 1.0, 1.0),
            aa: QuadAA::FillStroke {
                rect,
                radii,
                stroke_color: crate::Color::rgba(0.0, 0.0, 1.0, 1.0),
                stroke_width: 1.5,
            },
            opacity: 1.0,
        };
        let vertices = gui_vertices(&[triangle], 100.0, 100.0, None);
        for v in &vertices {
            assert_eq!(v.aa_mode, 2.0, "fill+stroke mode must be tagged 2.0");
            assert_eq!(v.rect_size, [20.0, 20.0]);
            assert_eq!(v.corner_radii, [4.0, 4.0, 4.0, 4.0]);
            assert_eq!(v.stroke_width, 1.5);
            assert_eq!(
                v.stroke_color,
                [0.0, 0.0, 1.0, 1.0],
                "stroke color is linearized the same way the fill color is"
            );
        }
    }

    #[test]
    fn clear_color_is_linearized_backdrop() {
        // The backdrop literal is authored in sRGB and linearized for the
        // linear intermediate; the linear red channel must be below the
        // authored 0.09 (sRGB compresses the dark end).
        let clear = clear_color();
        let expected = crate::types::srgb_to_linear(0.09) as f64;
        assert!((clear.r - expected).abs() < 1e-6);
        assert!(clear.r < 0.09, "linear value sits below the sRGB literal");
        assert_eq!(clear.a, 1.0);
    }

    #[test]
    fn present_wgsl_parses_and_validates() {
        // Static naga validation catches a present-shader typo in the default
        // `test` job rather than only on the windowed path (which no offscreen
        // GPU test exercises, since the harness has no surface).
        use wgpu::naga;
        let module = naga::front::wgsl::parse_str(include_str!("present.wgsl"))
            .expect("present WGSL must parse");
        let mut validator = naga::valid::Validator::new(
            naga::valid::ValidationFlags::all(),
            naga::valid::Capabilities::all(),
        );
        validator
            .validate(&module)
            .expect("present WGSL must pass naga validation");
    }

    #[test]
    fn ui_triangles_wgsl_parses_and_validates() {
        // #496: static naga validation for the SDF coverage math added to
        // `ui_triangles.wgsl` — the same safety net
        // `present_wgsl_parses_and_validates` already gives `present.wgsl`,
        // catching a shader typo in the default `test` job rather than only
        // on a GPU-gated path.
        use wgpu::naga;
        let module = naga::front::wgsl::parse_str(include_str!("ui_triangles.wgsl"))
            .expect("ui_triangles WGSL must parse");
        let mut validator = naga::valid::Validator::new(
            naga::valid::ValidationFlags::all(),
            naga::valid::Capabilities::all(),
        );
        validator
            .validate(&module)
            .expect("ui_triangles WGSL must pass naga validation");
    }

    #[test]
    fn present_flags_uniform_size_matches_wgsl_layout() {
        // Regression guard for the reintroduced-#149 bind-group-0/binding-2
        // panic on macOS Metal: "the buffer bound at binding index 2 is bound
        // with size 16 where the shader expects 32". `present.wgsl`'s
        // `PresentFlags` originally padded with a `vec3<u32>` field, which
        // WGSL's host-shareable layout rules align to 16 bytes — pushing the
        // whole struct to 32 bytes — while `present_flags_bytes` only ever
        // wrote a flat 16-byte `[u32; 4]`. Neither side caught it: naga
        // parses and validates the WGSL fine (it's legal WGSL), and the old
        // Lavapipe CI job had no Vulkan Validation Layers to reject the
        // mismatched bind group (that gap is now closed by #153/#154's
        // `vvl_regression` test + CI log-grep).
        //
        // This test closes the same gap statically, without a `wgpu::Device`:
        // it computes `PresentFlags`'s size via naga's own layout algorithm —
        // the same rules `wgpu-core` enforces at bind-group-creation/draw
        // time — and checks it against the actual bytes
        // `present_flags_bytes`/`create_present_flags_buffer` upload.
        use wgpu::naga;
        let module = naga::front::wgsl::parse_str(include_str!("present.wgsl"))
            .expect("present WGSL must parse");

        let flags_handle = module
            .types
            .iter()
            .find(|(_, ty)| ty.name.as_deref() == Some("PresentFlags"))
            .map(|(handle, _)| handle)
            .expect("present.wgsl must declare a `PresentFlags` struct");

        let mut layouter = naga::proc::Layouter::default();
        layouter
            .update(module.to_ctx())
            .expect("present.wgsl's types must have a valid host-shareable layout");
        let wgsl_size = layouter[flags_handle].size as usize;

        let cpu_size = std::mem::size_of_val(&present_flags_bytes(true, false));

        assert_eq!(
            cpu_size, wgsl_size,
            "present.wgsl's `PresentFlags` struct is {wgsl_size} bytes under WGSL's \
             host-shareable layout rules, but `present_flags_bytes` uploads {cpu_size} \
             bytes — wgpu will reject (or, without validation, misread) the binding-2 \
             uniform. Keep the CPU buffer and the WGSL struct's byte size in lock-step; \
             watch for `vec3`/`vec2` padding fields, which align to 16 bytes and can \
             silently grow the struct past a same-looking flat array on the CPU side."
        );
    }

    #[test]
    fn render_outcome_is_copy_eq() {
        let drawn = RenderOutcome::Drawn;
        let copy = drawn;
        assert_eq!(drawn, copy);
    }

    #[test]
    fn resize_zero_width_is_skipped() {
        assert_eq!(clamp_resize(0, 720), None);
    }

    #[test]
    fn resize_zero_height_is_skipped() {
        assert_eq!(clamp_resize(1280, 0), None);
    }

    #[test]
    fn resize_passes_through_non_zero_dimensions() {
        assert_eq!(clamp_resize(1280, 720), Some((1280, 720)));
    }

    /// DPR set shared by every sweep below: the seven required ratios
    /// plus three mismatched-axis pairs, since a clip is 2-D and an axis
    /// can scale independently of the other (a non-square pixel density,
    /// or simply two different values passed for `device_pixel_ratio_x`/
    /// `_y`).
    const SWEEP_DPRS: [(f32, f32); 10] = [
        (1.0, 1.0),
        (1.25, 1.25),
        (1.5, 1.5),
        (1.75, 1.75),
        (2.0, 2.0),
        (2.5, 2.5),
        (3.0, 3.0),
        (1.25, 1.5),
        (1.5, 1.25),
        (1.0, 2.0),
    ];

    fn sweep_contained(b: ClipBox, ancestor: ClipBox) -> bool {
        b.0 >= ancestor.0
            && b.0 + b.2 <= ancestor.0 + ancestor.2
            && b.1 >= ancestor.1
            && b.1 + b.3 <= ancestor.1 + ancestor.3
    }

    /// The pixels of `start..end` to look at on one axis: `start`, and each
    /// of `edges` inside. No box begins or ends between two of them, so the
    /// boxes that cover one of these cover all pixels up to the next, and
    /// the first pixel with a fault is always one of them.
    fn sweep_samples(start: u32, end: u32, edges: impl Iterator<Item = u32>) -> Vec<u32> {
        let mut samples: Vec<u32> = std::iter::once(start)
            .chain(edges)
            .filter(|pixel| (start..end).contains(pixel))
            .collect();
        samples.sort_unstable();
        samples.dedup();
        samples
    }

    /// #504 sixth follow-up review, fourth round: the required
    /// parameterized sweep — a fourth round of point tests each finding
    /// one new counterexample is what this replaces (see this review
    /// round's own instruction). Drives the *real* `text_field_editable`
    /// across [`SWEEP_DPRS`], the field's own logical position stepped
    /// by 0.05 across 3px (so the highlight's own edges sweep through
    /// every fractional relationship to the physical pixel grid), a
    /// fractional "scroll" offset (round 1's reviewer flagged scrolling
    /// specifically — the field's own `rect.origin.y` shifted by a
    /// fractional amount per step, approximating `walker::
    /// render_scroll_area`'s real mechanism without needing the full
    /// `AppTree`/layout pipeline), and an ancestor clip
    /// (`Primitive::PushClip`, as a real `ScrollArea` would push) with
    /// *each of its four edges in turn* swept across both coincident and
    /// non-coincident positions relative to the highlight's matching
    /// edge (fifth round: the fourth round's own sweep only ever moved
    /// the ancestor's left edge, leaving the other three — and the y
    /// axis entirely — untested for ancestor/highlight coincidence; this
    /// is four separate linear passes, not a full cartesian product
    /// across all four, to keep runtime bounded).
    ///
    /// Covers the containment-vs-partition pairing this round's
    /// `PushSelectionPass` passes actually reach (`PushClip` ancestor,
    /// `PushSelectionPass` children) — [`push_clip_nesting_sweep`] below
    /// covers the *other* reachable pairing, plain `PushClip` nested
    /// inside plain `PushClip`, which needs its own dedicated sweep
    /// because that relationship's failure mode (two independently-
    /// rounded, possibly logically-disjoint boxes) does not arise here:
    /// every pass's own box is built from the ancestor's *already-
    /// resolved* edges copied directly, plus the shared snapped
    /// boundary, never a second independent rounding of a possibly-
    /// disjoint rect — see [`apply_clip_primitive`]'s own doc for why a
    /// plain `PushClip` nested *inside* a selection pass remains
    /// deliberately unswept (confirmed unreachable today).
    ///
    /// Asserts the three required invariants on every sweep point: (a)
    /// every selection pass's resolved box is contained in the
    /// ancestor's, (b) the five passes are pairwise disjoint and their
    /// union is exactly the ancestor (checked on a small physical-pixel
    /// window around the highlight's own bounds — the only place a
    /// seam could ever occur — at one pixel for each run of pixels that
    /// the same boxes cover, see [`sweep_samples`]), and (c) the
    /// `Selected` pass's own resolved pixels are a subset of the
    /// highlight's pixel-center set (Rule 2).
    /// Invariant (d) — scissor ⊆ outward-rounded logical intersection —
    /// is deliberately *not* checked here: at 1.25x an ancestor edge at
    /// `23.05` floors to physical `28` while the highlight's own left
    /// edge at `23` snaps to physical `29`, so `PlainLeft`'s box is
    /// `[28, 29)` even though the *logical* intersection of the ancestor
    /// and the plain-left region is empty there — correctly so, since
    /// physical pixel `28` is still inside the ancestor's own box
    /// (invariant b) and its center `28.5` sits outside the highlight
    /// (Rule 3's intended fringe pixel, painted plain). Applying (d) to
    /// a selection pass would flag this correct behavior as a bug;
    /// [`push_clip_nesting_sweep`] applies (d) only where it belongs.
    ///
    /// Also drives this round's own named repro directly (selection/
    /// ancestor tie at x=23 @1.25x) — not merely as an incidental sweep
    /// hit.
    #[test]
    fn text_field_selection_clip_sweep_satisfies_containment_partition_and_pixel_center_invariants()
    {
        use crate::components::text_field_editable;
        use crate::text_edit::TextEditState;
        use crate::theme::WgpuTheme;
        use crate::types::{Primitive, SelectionPass};
        use mikui_text::{BitmapTextSystem, FontId};

        let theme = WgpuTheme::default();
        let text_system = BitmapTextSystem::new();
        let style = theme.input(true);
        let value = "mikui field value";
        let target_w = 2000u32;
        let target_h = 2000u32;
        const PASSES: [SelectionPass; 5] = [
            SelectionPass::PlainLeft,
            SelectionPass::PlainRight,
            SelectionPass::Top,
            SelectionPass::Bottom,
            SelectionPass::Selected,
        ];

        let mut sweep_points = 0u32;
        let mut named_tie_holds = false;

        for &(dpr_x, dpr_y) in &SWEEP_DPRS {
            for step in 0..60 {
                let origin_x = 10.0 + step as f32 * 0.05;
                // Fractional "scroll" translation on the other axis, so
                // both axes sweep through fractional physical positions
                // across the same loop without an O(step^2) blow-up.
                let scroll_y = (step % 11) as f32 * 0.37;
                let rect = Rect::new(
                    crate::Point::new(origin_x, 10.0 + scroll_y),
                    crate::Size::new(200.0, 36.0),
                );
                let mut state = TextEditState::new(value);
                state.move_home(false);
                for _ in 0..7 {
                    state.move_right(true);
                }
                let mut scene = Scene::new(crate::Size::new(2000.0, 2000.0));
                text_field_editable(
                    &mut scene,
                    rect,
                    &state,
                    style,
                    &text_system,
                    FontId::BITMAP,
                    false,
                );
                let Some(highlight_rect) = scene.primitives.iter().find_map(|p| match p {
                    Primitive::PushSelectionPass(r, SelectionPass::Selected) => Some(*r),
                    _ => None,
                }) else {
                    continue;
                };

                // Four separate linear passes, one per ancestor edge,
                // each swept across the matching highlight edge's own
                // ~3px fractional range (coincident and non-coincident)
                // while the other three ancestor edges stay wide open.
                #[derive(Clone, Copy)]
                enum SweptEdge {
                    Left,
                    Right,
                    Top,
                    Bottom,
                }
                for swept in [
                    SweptEdge::Left,
                    SweptEdge::Right,
                    SweptEdge::Top,
                    SweptEdge::Bottom,
                ] {
                    for ancestor_step in 0..30 {
                        let offset = -1.5 + ancestor_step as f32 * 0.1;
                        let (base_edge, horizontal) = match swept {
                            SweptEdge::Left => (highlight_rect.origin.x, true),
                            SweptEdge::Right => (highlight_rect.width_end(), true),
                            SweptEdge::Top => (highlight_rect.origin.y, false),
                            SweptEdge::Bottom => (highlight_rect.height_end(), false),
                        };
                        let moved_edge = base_edge + offset;
                        let ancestor = match swept {
                            SweptEdge::Left => Rect::new(
                                crate::Point::new(moved_edge, -10_000.0),
                                crate::Size::new(20_000.0, 20_000.0),
                            ),
                            SweptEdge::Right => Rect::new(
                                crate::Point::new(-10_000.0, -10_000.0),
                                crate::Size::new(moved_edge + 10_000.0, 20_000.0),
                            ),
                            SweptEdge::Top => Rect::new(
                                crate::Point::new(-10_000.0, moved_edge),
                                crate::Size::new(20_000.0, 20_000.0),
                            ),
                            SweptEdge::Bottom => Rect::new(
                                crate::Point::new(-10_000.0, -10_000.0),
                                crate::Size::new(20_000.0, moved_edge + 10_000.0),
                            ),
                        };
                        let mut base_stack = Vec::new();
                        let mut base_logical = Vec::new();
                        apply_clip_primitive(
                            &Primitive::PushClip(ancestor),
                            &mut base_stack,
                            &mut base_logical,
                            dpr_x,
                            dpr_y,
                            target_w,
                            target_h,
                            None,
                        );
                        let Some(ancestor_box) =
                            resolved_scissor(base_stack.last().copied(), target_w, target_h)
                        else {
                            continue;
                        };

                        let mut pass_boxes = [None; 5];
                        for (i, pass) in PASSES.iter().enumerate() {
                            let mut cs = base_stack.clone();
                            let mut cl = base_logical.clone();
                            apply_clip_primitive(
                                &Primitive::PushSelectionPass(highlight_rect, *pass),
                                &mut cs,
                                &mut cl,
                                dpr_x,
                                dpr_y,
                                target_w,
                                target_h,
                                None,
                            );
                            pass_boxes[i] =
                                resolved_scissor(cs.last().copied(), target_w, target_h);
                        }
                        sweep_points += 1;

                        // (a) containment.
                        for b in pass_boxes.iter().flatten() {
                            assert!(
                                sweep_contained(*b, ancestor_box),
                                "dpr ({dpr_x}, {dpr_y}), origin_x {origin_x}, \
                                 moved_edge {moved_edge}: a selection \
                                 pass's box {b:?} escaped its ancestor's \
                                 {ancestor_box:?}"
                            );
                        }

                        // (b) pairwise-disjoint + union-equals-ancestor,
                        // windowed to a small margin around the
                        // highlight's own physical bounds (the only
                        // place a seam could ever occur).
                        let win_x0 = (highlight_rect.origin.x * dpr_x - 5.0)
                            .floor()
                            .max(ancestor_box.0 as f32) as u32;
                        let win_x1 = (highlight_rect.width_end() * dpr_x + 5.0)
                            .ceil()
                            .min((ancestor_box.0 + ancestor_box.2) as f32)
                            as u32;
                        let win_y0 = (highlight_rect.origin.y * dpr_y - 5.0)
                            .floor()
                            .max(ancestor_box.1 as f32) as u32;
                        let win_y1 = (highlight_rect.height_end() * dpr_y + 5.0)
                            .ceil()
                            .min((ancestor_box.1 + ancestor_box.3) as f32)
                            as u32;
                        let boxes = || pass_boxes.iter().flatten();
                        let xs =
                            sweep_samples(win_x0, win_x1, boxes().flat_map(|b| [b.0, b.0 + b.2]));
                        let ys =
                            sweep_samples(win_y0, win_y1, boxes().flat_map(|b| [b.1, b.1 + b.3]));
                        for &py in &ys {
                            for &px in &xs {
                                let coverage = boxes()
                                    .filter(|b| {
                                        px >= b.0 && px < b.0 + b.2 && py >= b.1 && py < b.1 + b.3
                                    })
                                    .count();
                                assert_eq!(
                                    coverage, 1,
                                    "dpr ({dpr_x}, {dpr_y}), origin_x {origin_x}, \
                                     moved_edge {moved_edge}: physical pixel \
                                     ({px}, {py}) is covered by {coverage} \
                                     passes, not exactly 1"
                                );
                            }
                        }

                        // (c) the `Selected` pass's own resolved pixels
                        // are a subset of the highlight's pixel-center
                        // set.
                        if let Some(selected_box) = pass_boxes[4] {
                            for px in selected_box.0..(selected_box.0 + selected_box.2) {
                                let center = px as f32 + 0.5;
                                assert!(
                                    center >= highlight_rect.origin.x * dpr_x
                                        && center < highlight_rect.width_end() * dpr_x,
                                    "dpr ({dpr_x}, {dpr_y}), origin_x {origin_x}: \
                                     selected physical pixel {px} (center \
                                     {center}) sits outside the highlight's \
                                     own pixel-center range [{}, {})",
                                    highlight_rect.origin.x * dpr_x,
                                    highlight_rect.width_end() * dpr_x
                                );
                            }
                        }

                        if horizontal
                            && (highlight_rect.origin.x - 23.0).abs() < 0.03
                            && (dpr_x - 1.25).abs() < f32::EPSILON
                            && (dpr_y - 1.25).abs() < f32::EPSILON
                            && (moved_edge - 23.0).abs() < 0.03
                        {
                            named_tie_holds = true;
                        }
                    }
                }
            }
        }
        assert!(sweep_points > 1000, "sweep must actually run many points");
        assert!(
            named_tie_holds,
            "named repro (selection/ancestor tie at x=23 @1.25x) was never \
             actually hit by the sweep"
        );
    }

    /// #267 review follow-up: a `Primitive::PushClip` pushed inside an
    /// active transform scope must narrow against where its rect
    /// *actually lands on screen*, not its own untransformed logical
    /// coordinates — a rotated/scaled `ScrollArea`/`TextField` clips its
    /// (correctly transformed) content against a stale, untransformed
    /// box otherwise. Named repro from the review: a 20x20 logical clip
    /// doubled by an active 2x scale must resolve to a 40x40 physical
    /// scissor, not 20x20.
    #[test]
    fn push_clip_under_an_active_scale_resolves_to_the_scaled_box() {
        use crate::types::{ActiveTransform, Affine2, Primitive};

        let target_w = 200u32;
        let target_h = 200u32;
        let rect = Rect::new(crate::Point::new(0.0, 0.0), crate::Size::new(20.0, 20.0));

        let mut stack = Vec::new();
        let mut logical = Vec::new();
        apply_clip_primitive(
            &Primitive::PushClip(rect),
            &mut stack,
            &mut logical,
            1.0,
            1.0,
            target_w,
            target_h,
            None,
        );
        let unscaled = resolved_scissor(stack.last().copied(), target_w, target_h).unwrap();
        assert_eq!(unscaled, (0, 0, 20, 20));

        let transform = ActiveTransform {
            affine: Affine2::around_pivot(crate::Point::new(0.0, 0.0), 0.0, 2.0),
            opacity: 1.0,
        };
        let mut scaled_stack = Vec::new();
        let mut scaled_logical = Vec::new();
        apply_clip_primitive(
            &Primitive::PushClip(rect),
            &mut scaled_stack,
            &mut scaled_logical,
            1.0,
            1.0,
            target_w,
            target_h,
            Some(&transform),
        );
        let scaled = resolved_scissor(scaled_stack.last().copied(), target_w, target_h).unwrap();
        assert_eq!(
            scaled,
            (0, 0, 40, 40),
            "a clip pushed under an active 2x scale must resolve to a \
             doubled scissor box, not the untransformed 20x20 one"
        );
    }

    /// #504 sixth follow-up review, fifth round: the required new sweep
    /// for the review's own counterexample — the fourth round's
    /// `PushClip` handling rounded a pushed rect's own edges
    /// independently *before* ever checking whether they were disjoint
    /// from its ancestor in logical space, so two genuinely disjoint (or
    /// merely touching) clips could round toward each other into a
    /// spurious non-empty physical overlap. See [`LogicalEdges`]'s own
    /// doc for the exact mechanism.
    ///
    /// Sweeps the child's near/far edge across the *entire* range from
    /// clearly-before the ancestor's own range, through touching,
    /// straddling, nested, straddling the far edge, touching, and
    /// clearly-after — on both axes, under every [`SWEEP_DPRS`] ratio,
    /// and nested one level deeper under a fractional-origin grandparent
    /// `PushClip` (approximating a scrolled ancestor). Checks every
    /// point against: (a) containment (if non-empty, the child's box is
    /// a subset of the ancestor's own), (d) `scissor ⊆
    /// outward_round_edges(L)` where `L` is the *actual* logical
    /// intersection [`apply_clip_primitive`] computed (read directly off
    /// `clip_logical_stack`, so this traces the real production value,
    /// not a reimplementation of it), and — the specific invariant this
    /// round's review asked for — a logically empty `L` must resolve to
    /// `None`, full stop, regardless of how either side's edges round
    /// independently.
    ///
    /// Drives this round's own named repro directly: ancestor logical
    /// `[0, 10.1)`, child logical `[10.3, 20.3)` at 1.25x — logically
    /// disjoint, but the fourth round's mechanism rounded this to a
    /// spurious physical `[12, 13)`. Also drives the fourth round's own
    /// named repro (ancestor/nested-clip escape at x=23/23.1 @1.25x),
    /// which belongs here rather than in the `TextField` sweep above:
    /// it is a plain-`PushClip`-vs-plain-`PushClip` case, not a
    /// selection pass.
    #[test]
    fn push_clip_nesting_sweep_never_rounds_a_logically_disjoint_pair_into_overlap() {
        use crate::types::Primitive;

        fn contained(b: ClipBox, ancestor: ClipBox) -> bool {
            b.0 >= ancestor.0
                && b.0 + b.2 <= ancestor.0 + ancestor.2
                && b.1 >= ancestor.1
                && b.1 + b.3 <= ancestor.1 + ancestor.3
        }

        let target_w = 2000u32;
        let target_h = 2000u32;

        // One nesting level: grandparent (fractional-origin, approximating
        // a scrolled ancestor) -> ancestor -> child. Returns
        // `(child_box, child_logical, ancestor_box)`.
        fn resolve(
            grandparent_origin: (f32, f32),
            ancestor: Rect,
            child: Rect,
            dpr_x: f32,
            dpr_y: f32,
            target_w: u32,
            target_h: u32,
        ) -> (Option<ClipBox>, LogicalEdges, ClipBox) {
            let grandparent = Rect::new(
                crate::Point::new(grandparent_origin.0, grandparent_origin.1),
                crate::Size::new(1.0e5, 1.0e5),
            );
            let mut stack = Vec::new();
            let mut logical = Vec::new();
            apply_clip_primitive(
                &Primitive::PushClip(grandparent),
                &mut stack,
                &mut logical,
                dpr_x,
                dpr_y,
                target_w,
                target_h,
                None,
            );
            apply_clip_primitive(
                &Primitive::PushClip(ancestor),
                &mut stack,
                &mut logical,
                dpr_x,
                dpr_y,
                target_w,
                target_h,
                None,
            );
            let ancestor_box = resolved_scissor(stack.last().copied(), target_w, target_h)
                .unwrap_or((0, 0, target_w, target_h));
            apply_clip_primitive(
                &Primitive::PushClip(child),
                &mut stack,
                &mut logical,
                dpr_x,
                dpr_y,
                target_w,
                target_h,
                None,
            );
            let child_box = resolved_scissor(stack.last().copied(), target_w, target_h);
            let child_logical = *logical.last().unwrap();
            (child_box, child_logical, ancestor_box)
        }

        let mut sweep_points = 0u32;

        for &(dpr_x, dpr_y) in &SWEEP_DPRS {
            for &horizontal in &[true, false] {
                // Ancestor: logical [0, 2) on the swept axis, wide open
                // on the other — child: width 1, near edge swept from
                // clearly before 0 through clearly after 2.
                for step in 0..100 {
                    let cx0 = -2.0 + step as f32 * 0.05;
                    let (ancestor, child) = if horizontal {
                        (
                            Rect::new(crate::Point::new(0.0, -1.0e4), crate::Size::new(2.0, 2.0e4)),
                            Rect::new(crate::Point::new(cx0, -1.0e4), crate::Size::new(1.0, 2.0e4)),
                        )
                    } else {
                        (
                            Rect::new(crate::Point::new(-1.0e4, 0.0), crate::Size::new(2.0e4, 2.0)),
                            Rect::new(crate::Point::new(-1.0e4, cx0), crate::Size::new(2.0e4, 1.0)),
                        )
                    };
                    let (child_box, child_logical, ancestor_box) = resolve(
                        (-37.63, -52.17),
                        ancestor,
                        child,
                        dpr_x,
                        dpr_y,
                        target_w,
                        target_h,
                    );
                    sweep_points += 1;

                    if child_logical.is_empty() {
                        assert!(
                            child_box.is_none(),
                            "dpr ({dpr_x}, {dpr_y}), horizontal {horizontal}, cx0 {cx0}: \
                             logical intersection {child_logical:?} is empty but the \
                             resolved scissor was {child_box:?}, not None"
                        );
                        continue;
                    }
                    let Some(child_box) = child_box else {
                        continue;
                    };
                    // (a) containment.
                    assert!(
                        contained(child_box, ancestor_box),
                        "dpr ({dpr_x}, {dpr_y}), horizontal {horizontal}, cx0 {cx0}: \
                         child {child_box:?} escaped ancestor {ancestor_box:?}"
                    );
                    // (d) scissor ⊆ outward_round_edges(L).
                    let Some(bound) =
                        outward_round_edges(child_logical, dpr_x, dpr_y).to_clip_box()
                    else {
                        panic!(
                            "dpr ({dpr_x}, {dpr_y}), horizontal {horizontal}, cx0 {cx0}: \
                             non-empty logical {child_logical:?} outward-rounded to an \
                             empty box"
                        );
                    };
                    assert!(
                        contained(child_box, bound),
                        "dpr ({dpr_x}, {dpr_y}), horizontal {horizontal}, cx0 {cx0}: \
                         scissor {child_box:?} escaped outward_round_edges(L) {bound:?}"
                    );
                }
            }
        }
        assert!(sweep_points > 1000, "sweep must actually run many points");

        // Named repro 1 (#504 sixth follow-up review, fifth round): the
        // review's own counterexample — logically disjoint, rounded into
        // a spurious overlap by the fourth round's mechanism.
        {
            let dpr = 1.25_f32;
            let ancestor = Rect::new(crate::Point::new(0.0, 0.0), crate::Size::new(10.1, 100.0));
            let child = Rect::new(crate::Point::new(10.3, 0.0), crate::Size::new(10.0, 100.0));
            let (child_box, child_logical, _) =
                resolve((0.0, 0.0), ancestor, child, dpr, dpr, 800, 800);
            assert!(
                child_logical.is_empty(),
                "named repro (logically-disjoint ancestor/child) set up wrong: \
                 {child_logical:?} is not actually empty"
            );
            assert!(
                child_box.is_none(),
                "named repro (logically-disjoint ancestor/child at x=23): \
                 ancestor [0, 10.1), child [10.3, 20.3) at 1.25x resolved to \
                 {child_box:?}, not None"
            );
        }

        // Named repro 2 (#504 sixth follow-up review, fourth round):
        // ancestor/nested-clip escape at x=23/23.1 @1.25x — a plain
        // `PushClip` nested strictly inside another, confirming
        // containment holds by construction.
        {
            let dpr = 1.25_f32;
            let ancestor = Rect::new(crate::Point::new(23.0, 0.0), crate::Size::new(2.0, 100.0));
            let child = Rect::new(crate::Point::new(23.1, 0.0), crate::Size::new(1.0, 100.0));
            let (child_box, _, ancestor_box) =
                resolve((0.0, 0.0), ancestor, child, dpr, dpr, 800, 800);
            let child_box = child_box.expect("named repro (nested escape): child must resolve");
            assert!(
                contained(child_box, ancestor_box),
                "named repro (ancestor/nested-clip escape): child {child_box:?} \
                 escaped ancestor {ancestor_box:?}"
            );
        }
    }
}
