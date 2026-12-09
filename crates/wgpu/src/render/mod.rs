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
#[cfg(not(target_arch = "wasm32"))]
use std::sync::Arc;

use bytemuck::{Pod, Zeroable};
#[cfg(not(target_arch = "wasm32"))]
use wgpu::util::DeviceExt;
#[cfg(not(target_arch = "wasm32"))]
use winit::window::Window;

#[cfg(not(target_arch = "wasm32"))]
use backdrop::{BackdropBlur, BackdropCompositeTarget};
#[cfg(not(target_arch = "wasm32"))]
use image::{build_image_pipeline, image_vertex_buffer, ImageTextures};
#[cfg(not(target_arch = "wasm32"))]
use shadow::{build_shadow_pipeline, shadow_vertex_buffer, shadow_vertices_for_range};

#[cfg(not(target_arch = "wasm32"))]
use crate::render_command::{build_render_commands, classify_primitive, RenderCommand};
#[cfg(not(target_arch = "wasm32"))]
use crate::types::Backdrop;
use crate::types::QuadAA;
#[cfg(test)]
use crate::types::Rect;
use crate::CornerRadii;
use crate::GuiTriangle;
#[cfg(not(target_arch = "wasm32"))]
use crate::{tessellate_primitives, Scene};
#[cfg(not(target_arch = "wasm32"))]
use mikui_core::error::MikuiError;
#[cfg(not(target_arch = "wasm32"))]
use mikui_text::TextSystem;

// Native-only: both only ever appear inside this module's `not(wasm32)`
// `Renderer` (`FontId` on `Renderer::slug_font_id`/`set_slug_font`,
// `SlugBlobCache`/`SlugConfig` on its owned `slug_text_cache`). The
// wasm32/browser host (`render::embedded::EmbeddedRenderer`) threads its own
// equivalents through `mikui_web::canvas` (#374) instead of through this
// native-only `Renderer` type.
#[cfg(all(not(target_arch = "wasm32"), feature = "slug"))]
use mikui_text::FontId;
#[cfg(all(not(target_arch = "wasm32"), feature = "slug"))]
use mikui_vector2d::{SlugBlobCache, SlugConfig};
// Cross-platform: `PathPaint`/`PlacedSlugGlyph`/`AdapterPlacedStroke`/
// `AdapterPlacedVectorPath` back `scene_slug_glyphs`/`vector_path_paints`
// below, which `render::embedded::EmbeddedRenderer` (wasm32-compatible)
// calls too — see that module's own `use super::{...}` — so these stay
// available on every target the `slug` feature builds for (#374).
// `PreparedSlug`/`SlugAdapter` back only this module's native-only
// `Renderer` (`LaneDraw::Slug`, `draw_pass_segment`'s `slug_adapter`
// parameter), so they stay `not(wasm32)`-gated alongside it.
#[cfg(feature = "slug")]
use mikui_vector2d_wgpu::{
    PathPaint, PlacedSlugGlyph, PlacedStroke as AdapterPlacedStroke,
    PlacedVectorPath as AdapterPlacedVectorPath,
};
#[cfg(all(not(target_arch = "wasm32"), feature = "slug"))]
use mikui_vector2d_wgpu::{PreparedSlug, SlugAdapter};

/// A physical-pixel GPU scissor box: `(x, y, width, height)`, the same
/// shape [`resolved_scissor`] returns.
pub(crate) type ClipBox = (u32, u32, u32, u32);

/// A clip's exact logical-pixel edges (`x0, y0, x1, y1`), each tagged
/// with the [`ClipRounding`] that actually *determined* it — the mode of
/// whichever `PushClip`/`PushClipExact` primitive's own edge won the
/// `f32::max`/`min` narrowing at [`apply_clip_primitive`] time, not
/// necessarily the mode of the clip being pushed. This matters whenever
/// an ancestor's edge is the binding constraint for a narrower child: a
/// `TextField`'s `PushClipExact` passes nested inside a `ScrollArea`'s
/// plain `PushClip` must still round *that* ancestor edge with
/// `Outward`, the same way the `ScrollArea`'s own, unnarrowed scissor
/// does — tagging every narrowed edge with the pushed clip's own mode
/// regardless of provenance would round the exact same logical boundary
/// two different ways depending on which clip asks, reopening a version
/// of the seam bug this whole mechanism exists to close, just one level
/// up the clip stack. Kept as four plain edges rather than a [`Rect`]
/// (origin + size) deliberately — see [`apply_clip_primitive`]'s own doc
/// for why that distinction matters too.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct ClipEdges {
    x0: f32,
    x0_rounding: ClipRounding,
    y0: f32,
    y0_rounding: ClipRounding,
    x1: f32,
    x1_rounding: ClipRounding,
    y1: f32,
    y1_rounding: ClipRounding,
}

/// A draw's active clip (#336): its still-logical, not-yet-converted-to-
/// physical [`ClipEdges`] — `None` for an unclipped draw (see
/// [`apply_clip_primitive`] for how a clip that narrows to nothing is
/// represented instead, which is *not* this `None`). Converting to
/// physical pixels is deferred to draw time (see [`resolved_scissor`]),
/// not done at push time: the device-pixel ratio used at push time
/// inside a nested dispatch loop is always the frame's own single ratio
/// anyway, so deferring costs nothing, and keeping edges in logical space
/// all the way through is what lets narrowing stay exact (plain
/// `f32::max`/`min` on the edges themselves, never `Rect::intersect`'s
/// `origin + size` reconstruction). Cross-platform (unlike [`LaneDraw`]
/// below): both the native [`Renderer`] and the wasm32-compatible
/// [`embedded::EmbeddedRenderer`] carry this alongside their own,
/// separately-defined `LaneDraw` draw resources.
pub(crate) type ActiveClip = Option<ClipEdges>;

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
    },
    Backdrop(Backdrop, ActiveClip),
    #[cfg(feature = "slug")]
    Slug(PreparedSlug, ActiveClip),
    /// One `Image` primitive's draw resources (#196): a 6-vertex quad plus
    /// the bind group [`ImageTextures::resolve`] resolved its source to.
    /// Unlike `Backdrop`, this needs no deferred GPU work at draw time —
    /// it samples its own independent texture, not the frame — so it is
    /// fully prepared up front like `Triangles`/`Slug`.
    Image {
        buffer: wgpu::Buffer,
        bind_group: wgpu::BindGroup,
        clip: ActiveClip,
    },
    /// One `RenderCommand::Shadow` run's draw resources (#481 round 8): a
    /// batched vertex buffer covering every `Primitive::Shadow` in that
    /// run (see `shadow::shadow_vertices_for_range`), drawn through
    /// [`Renderer::shadow_pipeline`] — no bind group, unlike `Image`.
    Shadow {
        buffer: wgpu::Buffer,
        vertex_count: u32,
        clip: ActiveClip,
    },
}

#[cfg(not(target_arch = "wasm32"))]
impl LaneDraw {
    /// The clip (#336) this draw was recorded under. `Backdrop` is
    /// never passed to `draw_pass_segment` — callers split `lane_draws` at
    /// every `Backdrop` boundary and drive its own composite directly with
    /// its own clip instead — so this panics if it's ever asked.
    fn clip(&self) -> ActiveClip {
        match self {
            LaneDraw::Triangles { clip, .. }
            | LaneDraw::Image { clip, .. }
            | LaneDraw::Shadow { clip, .. } => *clip,
            #[cfg(feature = "slug")]
            LaneDraw::Slug(_, clip) => *clip,
            LaneDraw::Backdrop(_, _) => {
                unreachable!("callers split `lane_draws` at every Backdrop boundary")
            }
        }
    }
}

/// Host-owned GPU and frame — borrowed-resources entry point for embedding
/// mikui inside a third-party `wgpu` host (#175). Parallel to [`Renderer`]
/// (which owns instance/adapter/device/queue/surface via winit): see
/// [`embedded::EmbeddedRenderer`], which owns neither and records its pass
/// into the host's own command encoder and texture view instead.
pub mod embedded;

/// Real backdrop blur (#187): the dedicated two-pass GPU pipeline behind
/// `Primitive::Backdrop`. See [`backdrop::BackdropBlur`] for the design and
/// its own GPU acceptance tests (gated the same way as the ones below).
///
/// Native-only today: wired into the winit-owned [`Renderer`]'s own
/// `LaneDraw::Backdrop`/`Image` draw lanes, not (yet) into
/// [`embedded::EmbeddedRenderer`] — see #250 for extending the host-owned
/// path to the same backdrop-blur/image support.
#[cfg(not(target_arch = "wasm32"))]
mod backdrop;

/// Textured-quad pipeline behind `Primitive::Image` (#196): the pipeline/
/// shader builders, the vertex-mapping math, and [`image::ImageTextures`]
/// (the decode/upload/cache + host-texture registry). Native-only today —
/// see [`backdrop`]'s doc above.
#[cfg(not(target_arch = "wasm32"))]
mod image;

/// Analytic signed-distance pipeline behind `Primitive::Shadow` (#481
/// round 8): the pipeline/shader builders and the per-fragment blurred-
/// rounded-rect vertex-mapping math. Unlike [`backdrop`]/[`image`] above,
/// **cross-platform, not native-only**: both [`Renderer`] and
/// [`embedded::EmbeddedRenderer`] (the wasm32 `mikui-web` `webgpu-canvas`
/// host) wire it in, so a shadow renders identically everywhere rather
/// than only in the standalone winit-owned renderer.
mod shadow;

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
/// `WgpuTheme::default().card_elevated()` and reads back pixels, proving
/// the shadow halo is a genuinely measurable multi-pixel band, not merely
/// present-but-imperceptible in the scene. Same dual gate as
/// [`shadow_vector_gpu`].
#[cfg(all(test, feature = "gpu-tests", feature = "slug"))]
mod card_shadow_vector_gpu;

/// Pixel regression tests for `VectorPath` fill-rule and local-transform
/// semantics (#304): same-winding nested contours punch a hole under
/// even-odd and stay solid under non-zero, and a path-local `Affine2`
/// actually moves the rendered fill. Same dual gate as [`slug_gpu`].
#[cfg(all(test, feature = "gpu-tests", feature = "slug"))]
mod vector_path_fill_rule_gpu;

/// Preferred MSAA sample count for the UI pass.
///
/// **Re-enabled at `4` (#156, closes #95, supersedes #147).** Sprint 6 (#93)
/// pinned this to `1` on the theory that the MSAA-resolve-into-sRGB step was
/// double-applying sRGB encoding on macOS Metal. That diagnosis was wrong —
/// the actual #93 cause was the presentation-layer resize race, independently
/// closed by #101 (`CAMetalLayer presentsWithTransaction`) — but the fix
/// stayed deferred until the render pass had a linear intermediate to resolve
/// into. #135/#155 built that intermediate; #156 flips this constant back on
/// now that the resolve target is linear (`INTERMEDIATE_FORMAT`), not sRGB, so
/// a multisample resolve is a plain linear→linear average with no encode step
/// to double-apply — the double-encode bug is structurally impossible here,
/// not merely avoided.
///
/// `pick_sample_count` still probes the adapter and degrades to `1` on
/// hardware that doesn't advertise 4× MSAA on [`INTERMEDIATE_FORMAT`]; the
/// effective count is logged at [`Renderer::new`] and exposed via
/// [`Renderer::sample_count`].
#[cfg(not(target_arch = "wasm32"))]
const MSAA_SAMPLE_COUNT_PREF: u32 = 4;

/// Linear-space intermediate color format. Every lane (UI triangles, bitmap
/// text, Slug curves) renders into a texture of this format, so alpha blending
/// composites in physically-correct linear light; a final [present pass](present.wgsl)
/// encodes it to the (usually sRGB) surface. `Rgba8Unorm` is a plain linear
/// UNORM — no hardware sRGB encode on write — and matches the offscreen
/// harness `offscreen::TARGET_FORMAT` so windowed and headless paths blend
/// identically. See ADR 0006 §"Color space + blending". MSAA (#156) resolves
/// into this same linear target; the sRGB encode stays isolated in the
/// present pass.
#[cfg(not(target_arch = "wasm32"))]
const INTERMEDIATE_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Rgba8Unorm;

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
}

/// 2D UI renderer. Owns the wgpu device, the surface configuration, the
/// UI pipeline, and the optional multisampled color attachment.
///
/// Native-only (winit-owned surface/window) — see
/// [`embedded::EmbeddedRenderer`] for the host-owned counterpart that also
/// builds on wasm32, and `mikui_web`'s `webgpu` feature (#277) for the
/// wasm32 host that drives it against a browser `<canvas>`.
#[cfg(not(target_arch = "wasm32"))]
#[derive(Debug)]
pub struct Renderer {
    /// Held so the surface lifetime stays bound to a real window — the
    /// `Surface<'static>` we create from `Arc<Window>` borrows the window
    /// internally.
    _window: Arc<Window>,
    surface: wgpu::Surface<'static>,
    device: wgpu::Device,
    queue: wgpu::Queue,
    config: wgpu::SurfaceConfiguration,
    /// Effective MSAA sample count for the UI pass. `1` on adapters that
    /// don't support 4× MSAA on the chosen swapchain color format.
    sample_count: u32,
    ui_pipeline: wgpu::RenderPipeline,
    /// Linear-space intermediate color target ([`INTERMEDIATE_FORMAT`]) every
    /// lane composites into. Recreated on resize. The present pass samples it
    /// and encodes to the surface.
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
    /// Multisampled color attachment the UI pass renders into when
    /// `sample_count > 1`. Resolves into the **linear intermediate** target at
    /// end-of-pass. `None` on the 1× fallback, where the UI pass writes the
    /// intermediate view directly.
    msaa_color_view: Option<wgpu::TextureView>,
    /// Real backdrop blur GPU resources (#187), built against the linear
    /// intermediate's format. Resized alongside [`Self::intermediate_view`].
    backdrop_blur: BackdropBlur,
    /// Textured-quad pipeline for `Primitive::Image` (#196), built against
    /// the linear intermediate's format — same reasoning as
    /// [`Self::ui_pipeline`].
    image_pipeline: wgpu::RenderPipeline,
    /// Decode/upload cache + host-texture registry backing
    /// [`Renderer::register_texture`] and every `Image` draw. Persists
    /// across frames and resizes — resolution has no bearing on a
    /// texture's own pixels.
    image_textures: ImageTextures,
    /// Analytic signed-distance pipeline for `Primitive::Shadow` (#481
    /// round 8), built against the linear intermediate's format — same
    /// reasoning as [`Self::ui_pipeline`]/[`Self::image_pipeline`]. Unlike
    /// those two, also present on [`embedded::EmbeddedRenderer`] — see
    /// [`shadow`]'s own module doc.
    shadow_pipeline: wgpu::RenderPipeline,
    /// Native Slug glyph adapter (#66), present only when the `slug` feature is
    /// enabled. Built once against the swapchain format; invoked inside the UI
    /// render pass so Slug glyphs composite in scene paint order. Off-feature
    /// builds never construct it (v0.9.3 bitmap-only behavior).
    #[cfg(feature = "slug")]
    slug_adapter: SlugAdapter,
    /// The registered face component text routes through the Slug lane
    /// against, or `None` to keep every component render pass on the bitmap
    /// lane (#171 Part B.2). Set via [`Renderer::set_slug_font`]; `None` by
    /// default, so the wgpu-with-`slug` build stays byte-identical to the
    /// pre-#171 bitmap-only renderer until a caller opts a font in.
    #[cfg(feature = "slug")]
    slug_font_id: Option<FontId>,
    /// Persistent Slug blob cache backing #171 Part B.2's component call site
    /// ([`crate::slug_text::expand_slug_text`]). Held across frames so a warm
    /// cache never re-decodes or re-encodes an already-seen glyph (#171
    /// acceptance: "cache-hit path preserved").
    #[cfg(feature = "slug")]
    slug_text_cache: SlugBlobCache,
}

#[cfg(not(target_arch = "wasm32"))]
impl Renderer {
    /// Async constructor — requests an adapter, creates the device + queue,
    /// configures the surface, builds the UI pipeline.
    pub async fn new(window: Arc<Window>) -> Result<Self, MikuiError> {
        let size = window.inner_size();
        let width = size.width.max(1);
        let height = size.height.max(1);

        let instance = wgpu::Instance::default();
        let surface = instance
            .create_surface(window.clone())
            .map_err(|e| MikuiError::initialization(format!("create_surface failed: {e}")))?;

        let adapter = instance
            .request_adapter(&wgpu::RequestAdapterOptions {
                power_preference: wgpu::PowerPreference::HighPerformance,
                compatible_surface: Some(&surface),
                force_fallback_adapter: false,
                apply_limit_buckets: false,
            })
            .await
            .map_err(|e| MikuiError::initialization(format!("request_adapter failed: {e}")))?;

        let (device, queue) = adapter
            .request_device(&device_descriptor())
            .await
            .map_err(|e| MikuiError::initialization(format!("request_device failed: {e}")))?;

        let capabilities = surface.get_capabilities(&adapter);
        let default_format =
            capabilities.formats.first().copied().ok_or_else(|| {
                MikuiError::initialization("surface advertised no supported formats")
            })?;
        let format = capabilities
            .formats
            .iter()
            .copied()
            .find(wgpu::TextureFormat::is_srgb)
            .unwrap_or(default_format);
        let present_mode = capabilities
            .present_modes
            .iter()
            .copied()
            .find(|mode| *mode == wgpu::PresentMode::Fifo)
            .or_else(|| capabilities.present_modes.first().copied())
            .ok_or_else(|| MikuiError::initialization("surface advertised no present modes"))?;
        let alpha_mode = capabilities
            .alpha_modes
            .first()
            .copied()
            .ok_or_else(|| MikuiError::initialization("surface advertised no alpha modes"))?;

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
        surface.configure(&device, &config);

        // #101 root-cause fix (macOS only): switch the CAMetalLayer backing
        // this surface into synchronous-present mode so the fast-resize jerk
        // is eliminated at the presentation layer. See
        // [`enable_presents_with_transaction`].
        #[cfg(target_os = "macos")]
        enable_presents_with_transaction(&surface);

        // The MSAA probe runs against the linear intermediate format the UI
        // pass actually renders into, not the swapchain format.
        let color_flags = adapter
            .get_texture_format_features(INTERMEDIATE_FORMAT)
            .flags;
        let sample_count = pick_sample_count(color_flags, MSAA_SAMPLE_COUNT_PREF);
        eprintln!(
            "mikui-wgpu: MSAA sample_count={sample_count} (preferred={MSAA_SAMPLE_COUNT_PREF}) \
             on {INTERMEDIATE_FORMAT:?}"
        );

        // UI + Slug lanes target the linear intermediate; the surface format is
        // only seen by the present pass. The standalone path always composites
        // into the linear intermediate (never the swapchain directly), so it
        // always uses the pass-through fragment entry point — see
        // `embedded::fragment_entry_point_for` for the one other caller of
        // `build_ui_pipeline`, which picks between the two entry points based
        // on the *host's* target format.
        let ui_pipeline = build_ui_pipeline(
            &device,
            INTERMEDIATE_FORMAT,
            sample_count,
            "fs_ui_triangles",
        );
        let intermediate_view = create_intermediate_view(&device, width, height);
        let msaa_color_view = create_msaa_color_view(&device, width, height, sample_count);
        let backdrop_blur =
            BackdropBlur::new(&device, INTERMEDIATE_FORMAT, width, height, sample_count);

        let image_textures = ImageTextures::new(&device);
        let image_pipeline = build_image_pipeline(
            &device,
            INTERMEDIATE_FORMAT,
            sample_count,
            image_textures.bind_group_layout(),
        );
        let shadow_pipeline =
            build_shadow_pipeline(&device, INTERMEDIATE_FORMAT, sample_count, "fs_shadow");

        let (present_pipeline, present_bind_group_layout) = build_present_pipeline(&device, format);
        let present_sampler = create_present_sampler(&device);
        let present_flags_buffer = create_present_flags_buffer(&device, format.is_srgb());
        let present_bind_group = create_present_bind_group(
            &device,
            &present_bind_group_layout,
            &intermediate_view,
            &present_sampler,
            &present_flags_buffer,
        );

        #[cfg(feature = "slug")]
        let slug_adapter = SlugAdapter::new(&device, INTERMEDIATE_FORMAT, sample_count);

        Ok(Self {
            _window: window,
            surface,
            device,
            queue,
            config,
            sample_count,
            ui_pipeline,
            intermediate_view,
            present_pipeline,
            present_bind_group_layout,
            present_sampler,
            present_flags_buffer,
            present_bind_group,
            msaa_color_view,
            backdrop_blur,
            image_pipeline,
            image_textures,
            shadow_pipeline,
            #[cfg(feature = "slug")]
            slug_adapter,
            #[cfg(feature = "slug")]
            slug_font_id: None,
            #[cfg(feature = "slug")]
            slug_text_cache: SlugBlobCache::new(SlugConfig::new(16, 16, 1)),
        })
    }

    /// Select the registered [`FontId`] component text (every widget renders
    /// through exactly one [`Primitive::Text`](crate::Primitive::Text) seam)
    /// should route through the Slug lane against, or `None` to keep the
    /// bitmap lane as the sole path (#171 Part B.2's feature-gated
    /// selection). Per glyph/run that still can't be drawn as Slug — the
    /// font has no outline for it, or extraction fails — falls back to the
    /// bitmap lane automatically; the widget as a whole always renders.
    #[cfg(feature = "slug")]
    pub fn set_slug_font(&mut self, font_id: Option<FontId>) {
        self.slug_font_id = font_id;
    }

    /// Effective MSAA sample count picked at adapter probe time. `1` when
    /// the renderer fell back to no anti-aliasing on this device.
    pub fn sample_count(&self) -> u32 {
        self.sample_count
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
    pub fn register_texture(&mut self, view: &wgpu::TextureView) -> mikui_runtime::TextureHandle {
        mikui_runtime::TextureHandle(
            self.image_textures
                .register_host_texture(&self.device, view),
        )
    }

    /// Drop a previously-registered texture's bind group. A no-op if
    /// `handle` was never registered or was already unregistered — a host
    /// tearing down a texture it owns is not obligated to call this first,
    /// but doing so frees the bind group promptly instead of only on the
    /// next [`Self::register_texture`] cache churn.
    pub fn unregister_texture(&mut self, handle: mikui_runtime::TextureHandle) {
        self.image_textures.unregister_host_texture(handle.0);
    }

    /// The `wgpu::Device` this renderer owns — a host building its own GPU
    /// texture to pass to [`Self::register_texture`] creates it against
    /// this device (and its matching [`Self::queue`]), the same way an
    /// embedded host's own resources must share
    /// [`embedded::EmbeddedRenderer`]'s borrowed device.
    pub fn device(&self) -> &wgpu::Device {
        &self.device
    }

    /// The `wgpu::Queue` paired with [`Self::device`].
    pub fn queue(&self) -> &wgpu::Queue {
        &self.queue
    }

    /// Current surface size in physical pixels.
    pub fn size(&self) -> (u32, u32) {
        (self.config.width, self.config.height)
    }

    /// Reconfigure the surface (and the MSAA color attachment when
    /// applicable) for a new window size. No-op on `0×N` or `N×0` — wgpu
    /// refuses those.
    pub fn resize(&mut self, width: u32, height: u32) {
        let Some((width, height)) = clamp_resize(width, height) else {
            return;
        };
        self.config.width = width;
        self.config.height = height;
        self.surface.configure(&self.device, &self.config);
        self.intermediate_view = create_intermediate_view(&self.device, width, height);
        self.msaa_color_view =
            create_msaa_color_view(&self.device, width, height, self.sample_count);
        self.backdrop_blur.resize(&self.device, width, height);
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

    /// Tessellate `scene` against the supplied text system, upload the
    /// resulting triangles, issue the UI draw call and present.
    pub fn render(
        &mut self,
        scene: &Scene,
        text_system: &dyn TextSystem,
    ) -> Result<RenderOutcome, MikuiError> {
        let (frame, reconfigure_after_present) = match self.surface.get_current_texture() {
            wgpu::CurrentSurfaceTexture::Success(frame) => (frame, false),
            wgpu::CurrentSurfaceTexture::Suboptimal(frame) => (frame, true),
            wgpu::CurrentSurfaceTexture::Timeout
            | wgpu::CurrentSurfaceTexture::Occluded
            | wgpu::CurrentSurfaceTexture::Validation => return Ok(RenderOutcome::Skipped),
            wgpu::CurrentSurfaceTexture::Outdated | wgpu::CurrentSurfaceTexture::Lost => {
                return Ok(RenderOutcome::NeedsReconfigure);
            }
        };

        let view = frame
            .texture
            .create_view(&wgpu::TextureViewDescriptor::default());
        // The UI pass now clears + composites into the linear intermediate, so
        // the authored backdrop is linearized unconditionally (the target is
        // always linear, never the sRGB surface). The present pass handles the
        // sRGB encode.
        let clear = clear_color();

        let mut encoder = self
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("mikui-wgpu UI Encoder"),
            });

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
        // #434: `Renderer` (the native `WgpuApp` path) has no bold/medium
        // face API yet — see `WgpuApp`'s own `slug_font_id_bold`/
        // `slug_font_id_medium: None` doc at its `WalkOptions` construction
        // site. Only `EmbeddedRenderer` (the web canvas path
        // `mikui_web::canvas::mount` drives) wires real ones through — so a
        // native `Button` label still resolves `FontWeight::Medium` from
        // `WgpuTheme::button_style`, but falls back to the regular face
        // here, same no-op-when-absent contract as bold.
        #[cfg(feature = "slug")]
        let expanded_primitives = self.slug_font_id.is_some().then(|| {
            crate::slug_text::expand_slug_text(
                &scene.primitives,
                self.slug_font_id,
                None,
                None,
                text_system,
                &mut self.slug_text_cache,
            )
        });
        #[cfg(feature = "slug")]
        let primitives: &[crate::types::Primitive] =
            expanded_primitives.as_deref().unwrap_or(&scene.primitives);
        #[cfg(not(feature = "slug"))]
        let primitives: &[crate::types::Primitive] = &scene.primitives;

        let commands = build_render_commands(primitives, classify_primitive);
        let mut lane_draws: Vec<LaneDraw> = Vec::new();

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
        // this across axes is not fine.
        let device_pixel_ratio = self.config.width as f32 / scene.viewport.width.max(1.0);
        // The clip scissor's own y-axis ratio (#374 review follow-up
        // round 3) — computed the same way as `device_pixel_ratio` above,
        // just against the height axis, rather than reusing that one. See
        // `scissor_box_from_edges`'s doc comment for why reuse drifts from where
        // content is actually drawn once `self.config.width`/`height` carry
        // independent rounding (any non-square-pixel surface, worse once
        // `clamped_physical_size` is involved).
        let device_pixel_ratio_y = self.config.height as f32 / scene.viewport.height.max(1.0);

        // Tessellate a contiguous triangle-lane primitive range into one vertex
        // buffer, tagged with the clip rect (#336) active when that range was
        // pushed — or `None` when it yields no geometry.
        let make_triangles = |range: Range<usize>, clip: ActiveClip| -> Option<LaneDraw> {
            let triangles =
                tessellate_primitives(&primitives[range], text_system, device_pixel_ratio);
            let vertices = gui_vertices(&triangles, scene.viewport.width, scene.viewport.height);
            if vertices.is_empty() {
                return None;
            }
            let buffer = self
                .device
                .create_buffer_init(&wgpu::util::BufferInitDescriptor {
                    label: Some("mikui-wgpu UI Vertices"),
                    contents: bytemuck::cast_slice(&vertices),
                    usage: wgpu::BufferUsages::VERTEX,
                });
            Some(LaneDraw::Triangles {
                buffer,
                vertex_count: vertices.len() as u32,
                clip,
            })
        };

        let mut pending_triangles: Option<Range<usize>> = None;
        // #336: the active clip stack, each entry still-logical `ClipEdges`
        // (see `apply_clip_primitive`'s own doc for why converting to
        // physical pixels is deferred to draw time rather than done at push
        // time), narrowed by `Primitive::PushClip`/`PushClipExact` and
        // widened back by `Primitive::PopClip` as the `Clip` lane's markers
        // are visited below — see `render_command::RenderLane::Clip`. A
        // `Clip` command never coalesces with an adjacent drawable lane
        // (see `build_render_commands`'s lane-change invariant), so every
        // primitive accumulated into `pending_triangles` between two
        // flushes was pushed under exactly the clip in effect when the run
        // opened — `clip_stack.last()` at flush time is always that same
        // value.
        let mut clip_stack: Vec<ClipEdges> = Vec::new();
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
                        lane_draws.extend(make_triangles(open, clip_stack.last().copied()));
                    }
                    for primitive in &primitives[range] {
                        apply_clip_primitive(primitive, &mut clip_stack);
                    }
                }
                RenderCommand::SlugGlyphs(_) => {
                    // Flush any open triangle run so the Slug glyphs composite
                    // over exactly the primitives that preceded them.
                    if let Some(open) = pending_triangles.take() {
                        lane_draws.extend(make_triangles(open, clip_stack.last().copied()));
                    }
                    // Without the `slug` feature `classify_primitive` never
                    // emits a SlugGlyphs command, so this arm cannot run.
                    #[cfg(feature = "slug")]
                    {
                        let glyphs = scene_slug_glyphs(&primitives[range]);
                        // Slug glyphs are placed in the same logical-pixel
                        // viewport as everything else (#97, ADR 0006), but
                        // dilation (#157 Phase 2 step 4) and the small-text
                        // baseline snap (#157 Phase 3) need the frame's
                        // physical-pixels-per-logical-pixel ratio, computed
                        // once above (shared with the bitmap lane's own
                        // device-pixel snap, #157 Phase 4).
                        if let Some(prepared) = self.slug_adapter.prepare(
                            &self.device,
                            &self.queue,
                            [scene.viewport.width, scene.viewport.height],
                            device_pixel_ratio,
                            &glyphs,
                        ) {
                            lane_draws.push(LaneDraw::Slug(prepared, clip_stack.last().copied()));
                        }
                    }
                }
                RenderCommand::VectorPath(_) => {
                    // Flush any open triangle run so the vector paths
                    // composite over exactly the primitives that preceded
                    // them — same invariant as the Slug glyph arm above.
                    if let Some(open) = pending_triangles.take() {
                        lane_draws.extend(make_triangles(open, clip_stack.last().copied()));
                    }
                    // Without the `slug` feature `classify_primitive` never
                    // emits a VectorPath command, so this arm cannot run.
                    #[cfg(feature = "slug")]
                    {
                        let paths = scene_vector_paths(&primitives[range]);
                        let paints = vector_path_paints(&paths);
                        if let Some(prepared) = self.slug_adapter.prepare_path_paints(
                            &self.device,
                            &self.queue,
                            [scene.viewport.width, scene.viewport.height],
                            device_pixel_ratio,
                            &paints,
                        ) {
                            lane_draws.push(LaneDraw::Slug(prepared, clip_stack.last().copied()));
                        }
                    }
                }
                RenderCommand::Backdrop(_) => {
                    // Flush any open triangle run so the backdrop blur
                    // samples exactly the primitives that preceded it — same
                    // invariant as the Slug/VectorPath arms above.
                    if let Some(open) = pending_triangles.take() {
                        lane_draws.extend(make_triangles(open, clip_stack.last().copied()));
                    }
                    for primitive in &primitives[range] {
                        if let crate::types::Primitive::Backdrop(backdrop) = primitive {
                            lane_draws
                                .push(LaneDraw::Backdrop(*backdrop, clip_stack.last().copied()));
                        }
                    }
                }
                RenderCommand::Image(_) => {
                    // Flush any open triangle run so each image composites
                    // over exactly the primitives that preceded it — same
                    // invariant as every other non-triangle lane above.
                    if let Some(open) = pending_triangles.take() {
                        lane_draws.extend(make_triangles(open, clip_stack.last().copied()));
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
                        );
                        lane_draws.push(LaneDraw::Image {
                            buffer,
                            bind_group: bind_group.clone(),
                            clip: clip_stack.last().copied(),
                        });
                    }
                }
                RenderCommand::Shadow(_) => {
                    // Flush any open triangle run so every shadow composites
                    // over exactly the primitives that preceded it — same
                    // invariant as every other non-triangle lane above.
                    if let Some(open) = pending_triangles.take() {
                        lane_draws.extend(make_triangles(open, clip_stack.last().copied()));
                    }
                    let vertices = shadow_vertices_for_range(
                        &primitives[range.clone()],
                        scene.viewport.width,
                        scene.viewport.height,
                        device_pixel_ratio.min(device_pixel_ratio_y),
                    );
                    if let Some(buffer) = shadow_vertex_buffer(&self.device, &vertices) {
                        lane_draws.push(LaneDraw::Shadow {
                            buffer,
                            vertex_count: vertices.len() as u32,
                            clip: clip_stack.last().copied(),
                        });
                    }
                }
            }
        }
        if let Some(open) = pending_triangles.take() {
            lane_draws.extend(make_triangles(open, clip_stack.last().copied()));
        }

        {
            // UI/bitmap/Slug lanes composite into the linear intermediate. With
            // MSAA active the multisampled attachment resolves into the linear
            // intermediate (a correct linear→linear average); with MSAA off the
            // pass writes the intermediate view directly. The sRGB encode is the
            // separate present pass below — never here — so there is no
            // double-encode (the Sprint 6 v0.9.1 bug, closed by construction).
            //
            // A `Backdrop` draw (#187) is the one lane that cannot share this
            // pass: it needs to *sample* `self.intermediate_view`, which a
            // still-open pass targeting that same view is simultaneously
            // writing to. So the triangle/Slug run is split into contiguous
            // "pass segments" at every `Backdrop` boundary — each gets its
            // own tightly block-scoped `RenderPass` (so it's fully dropped,
            // not merely emptied, before the next segment's encoder work),
            // never a single pass spanning a `Backdrop`. Only the very first
            // segment's pass clears; every later one (including the segment
            // right after a `Backdrop`) loads, so a `Backdrop`'s own
            // `LoadOp::Load` passes and the triangle pass before/after it all
            // see the frame as one continuously-composited surface, exactly
            // as if they were one pass.
            let ui_pass_target = UiPassTarget {
                intermediate_view: &self.intermediate_view,
                msaa_color_view: self.msaa_color_view.as_ref(),
                clear,
            };
            let mut segment_start = 0usize;
            let mut cleared = false;
            for (i, draw) in lane_draws.iter().enumerate() {
                if !matches!(draw, LaneDraw::Backdrop(_, _)) {
                    continue;
                }
                draw_pass_segment(
                    &mut encoder,
                    &ui_pass_target,
                    &mut cleared,
                    &self.ui_pipeline,
                    &self.image_pipeline,
                    &self.shadow_pipeline,
                    #[cfg(feature = "slug")]
                    &self.slug_adapter,
                    &lane_draws[segment_start..i],
                    device_pixel_ratio,
                    device_pixel_ratio_y,
                    self.config.width,
                    self.config.height,
                );
                let LaneDraw::Backdrop(backdrop, clip) = draw else {
                    unreachable!("matches! above guarantees this arm")
                };
                // Pass 2 must draw into the same attachment the surrounding
                // UI segments composite into — the live MSAA color
                // attachment when MSAA is active, resolving back into
                // `intermediate_view`, never the resolved intermediate
                // directly (see `backdrop::BackdropBlur`'s "Compositing back
                // into the live MSAA attachment" doc note — mikui-wgpu#156).
                // #336: a clip that has narrowed to nothing (e.g. an inner
                // `ScrollArea` scrolled past an outer one's already-active
                // clip) skips the whole backdrop draw rather than asking
                // `wgpu` for a zero-size scissor rect.
                if let Some(scissor) = resolved_scissor(
                    *clip,
                    device_pixel_ratio,
                    device_pixel_ratio_y,
                    self.config.width,
                    self.config.height,
                ) {
                    let (draw_target, resolve_target) = match self.msaa_color_view.as_ref() {
                        Some(msaa) => (msaa, Some(&self.intermediate_view)),
                        None => (&self.intermediate_view, None),
                    };
                    self.backdrop_blur.composite(
                        &self.device,
                        &mut encoder,
                        BackdropCompositeTarget {
                            source: &self.intermediate_view,
                            draw_target,
                            resolve_target,
                        },
                        backdrop,
                        device_pixel_ratio,
                        scissor,
                    );
                }
                segment_start = i + 1;
            }
            draw_pass_segment(
                &mut encoder,
                &ui_pass_target,
                &mut cleared,
                &self.ui_pipeline,
                &self.image_pipeline,
                &self.shadow_pipeline,
                #[cfg(feature = "slug")]
                &self.slug_adapter,
                &lane_draws[segment_start..],
                device_pixel_ratio,
                device_pixel_ratio_y,
                self.config.width,
                self.config.height,
            );
        }

        // Present pass: encode the linear intermediate to the surface. A single
        // full-screen triangle samples the intermediate and (when the surface
        // is UNORM) applies the linear→sRGB OETF; an sRGB surface encodes on
        // write instead. The triangle covers every pixel, so the clear is only
        // to keep the freshly-acquired surface texture defined for validation.
        // See `present.wgsl` + ADR 0006 §"Color space + blending".
        {
            let mut present = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("mikui-wgpu Present Pass"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &view,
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

        self.queue.submit(Some(encoder.finish()));
        drop(view);
        self.queue.present(frame);
        if reconfigure_after_present {
            self.surface.configure(&self.device, &self.config);
        }
        Ok(RenderOutcome::Drawn)
    }
}

/// Draw one contiguous run of `draws` (never containing a `LaneDraw::Backdrop`
/// — callers split the full `lane_draws` list at every `Backdrop` boundary
/// before calling this, see [`Renderer::render`]) inside its own tightly
/// block-scoped render pass against `intermediate_view`. `*cleared` tracks
/// whether *any* earlier segment this frame has already cleared the target;
/// every segment after the first one loads instead, so a `Backdrop`'s own
/// `LoadOp::Load` passes and the triangle segments before/after it all
/// composite onto one continuously-built frame, exactly as if they were a
/// single pass. Always opens a pass, even for an empty `draws` slice — the
/// first segment of a frame whose very first primitive is a `Backdrop` still
/// needs *something* to apply the initial clear before that `Backdrop`
/// samples the target.
/// The intermediate's view + optional MSAA attachment + the frame's clear
/// color, bundled so [`draw_pass_segment`] stays under clippy's argument-count
/// lint.
#[cfg(not(target_arch = "wasm32"))]
struct UiPassTarget<'a> {
    intermediate_view: &'a wgpu::TextureView,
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
    draws: &[LaneDraw],
    device_pixel_ratio_x: f32,
    device_pixel_ratio_y: f32,
    target_width: u32,
    target_height: u32,
) {
    let load = if *cleared {
        wgpu::LoadOp::Load
    } else {
        wgpu::LoadOp::Clear(target.clear)
    };
    let color_attachment = match target.msaa_color_view {
        Some(msaa) => wgpu::RenderPassColorAttachment {
            view: msaa,
            depth_slice: None,
            resolve_target: Some(target.intermediate_view),
            ops: wgpu::Operations {
                load,
                store: wgpu::StoreOp::Store,
            },
        },
        None => wgpu::RenderPassColorAttachment {
            view: target.intermediate_view,
            depth_slice: None,
            resolve_target: None,
            ops: wgpu::Operations {
                load,
                store: wgpu::StoreOp::Store,
            },
        },
    };
    let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
        label: Some("mikui-wgpu UI Pass"),
        color_attachments: &[Some(color_attachment)],
        depth_stencil_attachment: None,
        timestamp_writes: None,
        occlusion_query_set: None,
        multiview_mask: None,
    });
    for draw in draws {
        // #336: every draw sets its own scissor rect explicitly, even back
        // to the full target for an unclipped one — `set_scissor_rect`
        // state persists across draws *within* this one pass, so a clipped
        // draw's scissor would otherwise leak onto the next, unrelated one.
        let Some((x, y, width, height)) = resolved_scissor(
            draw.clip(),
            device_pixel_ratio_x,
            device_pixel_ratio_y,
            target_width,
            target_height,
        ) else {
            // The clip narrowed to nothing (#336) — skip this draw rather
            // than asking `wgpu` for a zero-size scissor rect.
            continue;
        };
        pass.set_scissor_rect(x, y, width, height);
        match draw {
            LaneDraw::Triangles {
                buffer,
                vertex_count,
                ..
            } => {
                pass.set_pipeline(ui_pipeline);
                pass.set_vertex_buffer(0, buffer.slice(..));
                pass.draw(0..*vertex_count, 0..1);
            }
            #[cfg(feature = "slug")]
            LaneDraw::Slug(prepared, _) => {
                slug_adapter.draw(&mut pass, prepared);
            }
            LaneDraw::Backdrop(_, _) => {
                unreachable!("callers split `lane_draws` at every Backdrop boundary")
            }
            LaneDraw::Image {
                buffer, bind_group, ..
            } => {
                pass.set_pipeline(image_pipeline);
                pass.set_bind_group(0, bind_group, &[]);
                pass.set_vertex_buffer(0, buffer.slice(..));
                pass.draw(0..6, 0..1);
            }
            LaneDraw::Shadow {
                buffer,
                vertex_count,
                ..
            } => {
                pass.set_pipeline(shadow_pipeline);
                pass.set_vertex_buffer(0, buffer.slice(..));
                pass.draw(0..*vertex_count, 0..1);
            }
        }
    }
    *cleared = true;
}

/// How [`scissor_box_from_edges`] rounds a clip rect's logical edges to physical
/// pixels (#504 sixth follow-up review, second round).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum ClipRounding {
    /// Floor the near edge, ceil the far edge: a clip never shaves a whole
    /// device pixel off content that is genuinely unclipped. The general-
    /// purpose default every clip gets unless it explicitly opts into
    /// [`Nearest`](Self::Nearest) — e.g. `ScrollArea`'s own single, isolated
    /// clip scope relies on this never cutting a sliver off content that
    /// sits right at its own boundary.
    Outward,
    /// Round every edge to the nearest physical pixel instead. Two clips
    /// that share an exact logical boundary and both use `Nearest` resolve
    /// that shared edge to the *same* physical pixel, because the same
    /// function applied to the same input always agrees — `Outward` cannot
    /// make this guarantee: its far-edge `ceil` and the neighboring clip's
    /// near-edge `floor` disagree by one physical pixel whenever the
    /// physical value is fractional (any non-integer device-pixel ratio,
    /// e.g. 1.25x or 1.5x — review-reported, not hypothetical), so the two
    /// clips' scissors overlap by that one pixel and whichever draws last
    /// overpaints the other's ink there. Opt into this only for a group of
    /// sibling clips whose edges must tile *exactly* against each other
    /// with no overlap and no gap (`Primitive::PushClipExact`,
    /// `text_field_editable`'s five-pass selection partition) — it does
    /// *not* carry `Outward`'s "never shave a device pixel off genuinely
    /// unclipped content" guarantee, so it is the wrong choice for an
    /// isolated clip with no sibling to tile against.
    Nearest,
}

/// Convert a scene-space clip rect (#336, logical px, same space as every
/// other scene geometry — ADR 0006 §"Viewport units contract") to a
/// physical-pixel GPU scissor box, clamped to the color target's own
/// bounds. `None` (no active clip) scissors to the full target, matching
/// `wgpu`'s own default. `rounding` picks how each edge rounds — see
/// [`ClipRounding`].
///
/// Takes **separate** x/y ratios rather than one shared scalar (#374
/// review follow-up round 3) — each should be computed the same way this
/// function's own callers already derive one (`target_dimension as f32 /
/// scene.viewport.dimension`), per axis, not by reusing one axis's ratio
/// for the other. Content is actually drawn via the GPU's own NDC →
/// viewport transform, which maps each axis through *its own*
/// `target_dimension / viewport_dimension` with no extra step — so a
/// single scalar reused across axes (recovered from, say, the width axis
/// alone and applied to y too) drifts from where content actually lands
/// as soon as `target_width as f32 / target_height as f32` isn't exactly
/// `viewport.width / viewport.height`. That happens whenever either
/// physical dimension is clamped (`clamped_physical_size`, even the
/// uniform-scale-factor version of it from round 2 of this follow-up):
/// the *pre-rounding* scale is identical on both axes, but rounding each
/// axis's physical size to its own nearest integer independently still
/// leaves two different integers whose ratios to their own logical
/// dimensions no longer agree past the fourth significant digit — enough
/// to misplace a clip by several physical pixels on a sufficiently tall
/// page. Using each axis's own ratio here sidesteps that: it is exactly
/// the ratio the content on that axis was already drawn at, not a
/// reconstruction of it from the other axis's rounded integer.
///
/// Returns `None` when the box is empty after clamping — a clip rect
/// entirely outside the target, or one that was already empty going in.
/// `wgpu` rejects a zero-size scissor rect, so callers must skip the draw
/// entirely rather than ask for one.
///
/// Test-only (#504 sixth follow-up review, second round): every real
/// dispatch path narrows and converts a clip through [`apply_clip_primitive`]/
/// [`resolved_scissor`] now, which (unlike this function) can narrow
/// against an ancestor without re-deriving a stored edge. Kept as a
/// convenience wrapper over [`scissor_box_from_edges`] — taking one
/// top-level `Rect` plus a single `rounding` applied to all four of its
/// edges, rather than four independently-tagged [`ClipEdges`] — purely
/// because the existing test suite's fixtures are already `Rect`s with
/// no ancestor to disagree with them on rounding mode.
#[cfg(test)]
pub(crate) fn scissor_rect_px(
    clip: Option<Rect>,
    rounding: ClipRounding,
    device_pixel_ratio_x: f32,
    device_pixel_ratio_y: f32,
    target_width: u32,
    target_height: u32,
) -> Option<(u32, u32, u32, u32)> {
    let Some(rect) = clip else {
        return Some((0, 0, target_width, target_height));
    };
    scissor_box_from_edges(
        ClipEdges {
            x0: rect.origin.x,
            x0_rounding: rounding,
            y0: rect.origin.y,
            y0_rounding: rounding,
            x1: rect.width_end(),
            x1_rounding: rounding,
            y1: rect.height_end(),
            y1_rounding: rounding,
        },
        device_pixel_ratio_x,
        device_pixel_ratio_y,
        target_width,
        target_height,
    )
}

/// The shared conversion behind both [`scissor_rect_px`] (a single,
/// top-level `Rect`, every edge sharing one `rounding`) and
/// [`resolved_scissor`] (an already-narrowed [`ClipEdges`], each edge
/// with its own) — takes logical-pixel edges directly, never a `Rect`'s
/// `origin + size`, so a *narrowed* clip's far edge is the exact value
/// [`apply_clip_primitive`] computed via `f32::min`, not a reconstruction
/// through `width_end()` that can drift by a ulp (see that function's own
/// doc for why the reconstruction is the actual bug, not merely the
/// rounding mode).
///
/// Takes **separate** x/y device-pixel ratios rather than one shared
/// scalar (#374 review follow-up round 3) — each axis's content is drawn
/// via the GPU's own NDC → viewport transform through *its own*
/// `target_dimension / viewport_dimension`, so a single scalar reused
/// across axes (recovered from, say, the width axis alone) drifts from
/// where content actually lands as soon as the two axes' physical/
/// logical ratios don't agree past a few significant digits — which
/// happens whenever either physical dimension is independently rounded
/// to its own nearest integer. Using each axis's own ratio sidesteps
/// that: it is exactly the ratio the content on that axis was already
/// drawn at, never a reconstruction of it from the other axis.
///
/// Checks `x1 <= x0`/`y1 <= y0` in **logical** space first, before any
/// rounding: a degenerate input (e.g. the all-zero sentinel
/// [`apply_clip_primitive`] stores for "narrowed to nothing") must resolve
/// to "nothing to draw" even when its near edge's `floor` and far edge's
/// `ceil` would otherwise land a device pixel apart — `ClipRounding::
/// Outward` applies a *different* function to each edge, so comparing the
/// two post-rounding values can't reliably detect an empty input; only a
/// pre-rounding check can.
fn scissor_box_from_edges(
    edges: ClipEdges,
    device_pixel_ratio_x: f32,
    device_pixel_ratio_y: f32,
    target_width: u32,
    target_height: u32,
) -> Option<ClipBox> {
    if edges.x1 <= edges.x0 || edges.y1 <= edges.y0 {
        return None;
    }
    let round_near = |v: f32, rounding: ClipRounding| match rounding {
        ClipRounding::Outward => v.floor(),
        ClipRounding::Nearest => v.round(),
    };
    let round_far = |v: f32, rounding: ClipRounding| match rounding {
        ClipRounding::Outward => v.ceil(),
        ClipRounding::Nearest => v.round(),
    };
    let px0 = round_near(edges.x0 * device_pixel_ratio_x, edges.x0_rounding)
        .clamp(0.0, target_width as f32) as u32;
    let py0 = round_near(edges.y0 * device_pixel_ratio_y, edges.y0_rounding)
        .clamp(0.0, target_height as f32) as u32;
    let px1 = round_far(edges.x1 * device_pixel_ratio_x, edges.x1_rounding)
        .clamp(0.0, target_width as f32) as u32;
    let py1 = round_far(edges.y1 * device_pixel_ratio_y, edges.y1_rounding)
        .clamp(0.0, target_height as f32) as u32;
    if px1 <= px0 || py1 <= py0 {
        return None;
    }
    Some((px0, py0, px1 - px0, py1 - py0))
}

/// Apply one `Clip`-lane primitive to `clip_stack`, shared by every real
/// dispatch that walks one (the windowed [`Renderer`]'s own loop,
/// [`embedded::EmbeddedRenderer::render_into`], and [`capture::draw_images`]'s
/// separate image-only replay) — previously duplicated three times,
/// refactored into one function (#504 sixth follow-up review, second
/// round) so `PushClipExact`'s `ClipRounding::Nearest` mapping can only be
/// wrong in one place, not silently diverge between dispatch paths.
///
/// Narrows a pushed clip's **logical** edges against the active ancestor's
/// (`clip_stack.last()`) with plain `f32::max`/`f32::min` on the edge
/// values themselves, and defers converting to physical pixels to draw
/// time (see [`resolved_scissor`]). Two things to notice about *why* this
/// is the shape it is, not simpler ones that were tried and rejected:
///
/// - **Why not narrow via `Rect::intersect` then convert once, as the
///   pre-#504-round-7 code did?** That has a genuine ulp-drift gap:
///   `Rect::intersect` stores a narrowed rect's far edge as `origin +
///   size`, and a later `width_end()` call recomputes it by re-adding —
///   not guaranteed bit-identical to the original edge value when an
///   ancestor's own fractional-origin clip (e.g. a `ScrollArea` scrolled
///   to a non-whole offset) is the binding constraint for one sibling
///   clip but not another that shares the same logical boundary.
///   Tracking `(x0, y0, x1, y1)` edges directly and narrowing them with
///   `max`/`min` has no such gap: the narrowed far edge *is* `min(a, b)`,
///   never reconstructed from a stored size. This applies to *every*
///   nested clip across all three real dispatch paths, not just
///   `TextField`'s own passes — a `ScrollArea` nested inside another
///   `ScrollArea` narrows through this same code and gets the same fix,
///   even though neither one is `PushClipExact`.
/// - **Why not resolve each push to its own *physical* scissor box first
///   and intersect those as integers, as an earlier version of this
///   function did?** `floor`/`ceil`/`round` are each individually
///   monotone, so that seemed equivalent — but outward-rounding a clip's
///   own edges *independently*, before the shared boundary between a
///   clip and its ancestor is ever compared, can turn two clips that
///   only *touch* in logical space (one's far edge exactly equal to the
///   other's near edge — the normal case for a clip nested just inside
///   another's boundary) into physical boxes that *overlap* by one
///   pixel: each side gets inflated toward the other before anyone
///   checks whether they were actually disjoint. Checking emptiness in
///   logical space first, before any rounding happens, is what keeps a
///   touching-but-disjoint child clip resolving to "nothing to draw"
///   rather than a spurious 1px sliver.
///
/// Each edge of the narrowed result keeps the [`ClipRounding`] of
/// *whichever side's value won* the `max`/`min` comparison (`narrow_edge`,
/// below) — **including ties**: when a child's own edge is numerically
/// equal to its ancestor's, the ancestor's value *and* rounding mode win,
/// never the child's. A `TextField`'s `PushClipExact` (`Nearest`) passes
/// nested inside a `ScrollArea`'s plain `PushClip` (`Outward`) must still
/// round *that ancestor's* edge with `Outward` whenever it's the binding
/// one — including the ordinary case where the field fills its
/// `ScrollArea` exactly, so a selection pass's own edge coincides with
/// the `ScrollArea`'s edge rather than falling strictly inside it — the
/// same way the `ScrollArea`'s own, unnarrowed scissor already rounds it.
/// Tying the result to the *child's* mode instead (an earlier version of
/// this function, #504 sixth follow-up review, second round) is wrong:
/// at 1.25x, a shared edge at logical `x = 23` rounds to physical `28`
/// under `Outward` (`floor(23 * 1.25) = floor(28.75) = 28`) but `29`
/// under `Nearest` (`round(28.75) = 29`) — review-caught as a real,
/// one-column gap between a selection pass and the `ScrollArea` clipping
/// it, not merely a seam between two selection passes. Resolving ties
/// toward the ancestor instead doesn't reopen the original sibling-tiling
/// bug this mechanism exists to close: two sibling `PushClipExact` passes
/// can only tie with the *same* ancestor edge on opposite sides (one's
/// near edge, the other's far edge) if the ancestor's own box has zero
/// width or height there, which narrows to the empty sentinel below for
/// both — never two non-empty siblings disagreeing on a shared boundary.
///
/// A push that narrows to nothing (`x1 <= x0` or `y1 <= y0` against the
/// ancestor, or against its own edges when there is no ancestor) stores
/// the canonical "empty" sentinel (all four edges and roundings zeroed)
/// here — note this is `clip_stack`'s own entry, *not* [`ActiveClip`]: an
/// empty `clip_stack` (nothing ever pushed) and a `clip_stack` whose top
/// is this sentinel (a clip *was* pushed, but is degenerate) are
/// different states — the first means "unclipped, draw the full target",
/// the second means "skip this draw" — so they must stay distinguishable
/// by the stack's own length, not collapsed into one `Option` layer.
/// Narrowing the sentinel against any further rect's edges always stays
/// the sentinel (`0.min(anything) <= 0.max(anything)` never flips), so
/// emptiness propagates correctly through further nested pushes without
/// special-casing it beyond this one branch. `PopClip` stays balanced
/// either way.
pub(crate) fn apply_clip_primitive(
    primitive: &crate::types::Primitive,
    clip_stack: &mut Vec<ClipEdges>,
) {
    const EMPTY: ClipEdges = ClipEdges {
        x0: 0.0,
        x0_rounding: ClipRounding::Outward,
        y0: 0.0,
        y0_rounding: ClipRounding::Outward,
        x1: 0.0,
        x1_rounding: ClipRounding::Outward,
        y1: 0.0,
        y1_rounding: ClipRounding::Outward,
    };
    match primitive {
        crate::types::Primitive::PushClip(rect) | crate::types::Primitive::PushClipExact(rect) => {
            let own_rounding = if matches!(primitive, crate::types::Primitive::PushClipExact(_)) {
                ClipRounding::Nearest
            } else {
                ClipRounding::Outward
            };
            let (ox0, oy0, ox1, oy1) = (
                rect.origin.x,
                rect.origin.y,
                rect.width_end(),
                rect.height_end(),
            );
            // One function for both near and far edges, and for any pair of
            // clips that might need to share a boundary — ancestor-vs-child
            // today, possibly some other relationship tomorrow (#504 sixth
            // follow-up review, third round). `direction` alone picks the
            // comparison (`Near`: a *larger* ancestor value is more
            // restrictive; `Far`: a *smaller* one is) — the non-strict
            // "ties go to the ancestor" rule lives inside `narrow_edge`
            // itself, exactly once per direction, not restated at each of
            // the four call sites below, so near and far (or x and y)
            // cannot independently drift back to a strict comparison. See
            // this function's own doc comment for why a strict `>`/`<`
            // (ties go to the child, the pre-third-round rule) was wrong.
            #[derive(Clone, Copy)]
            enum EdgeDirection {
                Near,
                Far,
            }
            fn narrow_edge(
                own: f32,
                own_rounding: ClipRounding,
                parent: Option<(f32, ClipRounding)>,
                direction: EdgeDirection,
            ) -> (f32, ClipRounding) {
                let parent_wins = |px: f32| match direction {
                    EdgeDirection::Near => px >= own,
                    EdgeDirection::Far => px <= own,
                };
                match parent {
                    Some((px, p_rounding)) if parent_wins(px) => (px, p_rounding),
                    _ => (own, own_rounding),
                }
            }
            let parent = clip_stack.last().copied();
            let (nx0, nx0_rounding) = narrow_edge(
                ox0,
                own_rounding,
                parent.map(|p| (p.x0, p.x0_rounding)),
                EdgeDirection::Near,
            );
            let (ny0, ny0_rounding) = narrow_edge(
                oy0,
                own_rounding,
                parent.map(|p| (p.y0, p.y0_rounding)),
                EdgeDirection::Near,
            );
            let (nx1, nx1_rounding) = narrow_edge(
                ox1,
                own_rounding,
                parent.map(|p| (p.x1, p.x1_rounding)),
                EdgeDirection::Far,
            );
            let (ny1, ny1_rounding) = narrow_edge(
                oy1,
                own_rounding,
                parent.map(|p| (p.y1, p.y1_rounding)),
                EdgeDirection::Far,
            );
            let narrowed = if nx0 < nx1 && ny0 < ny1 {
                ClipEdges {
                    x0: nx0,
                    x0_rounding: nx0_rounding,
                    y0: ny0,
                    y0_rounding: ny0_rounding,
                    x1: nx1,
                    x1_rounding: nx1_rounding,
                    y1: ny1,
                    y1_rounding: ny1_rounding,
                }
            } else {
                EMPTY
            };
            clip_stack.push(narrowed);
        }
        crate::types::Primitive::PopClip => {
            clip_stack.pop();
        }
        _ => unreachable!(
            "classify_primitive routes only PushClip/PushClipExact/PopClip to RenderLane::Clip"
        ),
    }
}

/// The scissor to draw `clip` with, or `None` to skip the draw entirely
/// (#336: `wgpu` rejects a zero-size scissor rect, so a clip narrowed to
/// nothing must skip the draw rather than ask for one). `clip` carries
/// still-logical [`ClipEdges`] (see [`apply_clip_primitive`]); this is
/// where the deferred physical-pixel conversion actually happens, via the
/// same [`scissor_box_from_edges`] helper [`scissor_rect_px`] uses.
pub(crate) fn resolved_scissor(
    clip: ActiveClip,
    device_pixel_ratio_x: f32,
    device_pixel_ratio_y: f32,
    target_width: u32,
    target_height: u32,
) -> Option<ClipBox> {
    let Some(edges) = clip else {
        return Some((0, 0, target_width, target_height));
    };
    scissor_box_from_edges(
        edges,
        device_pixel_ratio_x,
        device_pixel_ratio_y,
        target_width,
        target_height,
    )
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
#[cfg(feature = "slug")]
fn scene_slug_glyphs(primitives: &[crate::Primitive]) -> Vec<PlacedSlugGlyph> {
    primitives
        .iter()
        .filter_map(|p| match p {
            crate::Primitive::SlugGlyph(glyph) => {
                use crate::types::srgb_to_linear;
                let [r, g, b, a] = glyph.color;
                Some(PlacedSlugGlyph {
                    color: [srgb_to_linear(r), srgb_to_linear(g), srgb_to_linear(b), a],
                    ..glyph.clone()
                })
            }
            _ => None,
        })
        .collect()
}

/// Collect the [`crate::types::PlacedVectorPath`]s carried by a primitive
/// slice, in order (#139). This is the scene-level seam between the renderer
/// and `Primitive::VectorPath` — parallel to [`scene_slug_glyphs`] above.
/// Pure collection: unlike `scene_slug_glyphs` (whose `PlacedSlugGlyph::color`
/// is already a raw `[f32; 4]` with no further type to lower), color
/// linearization and the local-[`Stroke`](crate::types::Stroke)-to-adapter
/// lowering happen downstream in [`vector_path_paints`], since this
/// function's return type is the scene primitive's own `Color`-typed struct
/// (keeping it a true round-trip: primitive slice → collected paths, with no
/// transformation, mirroring Sprint 7's `scene_slug_glyphs` test shape).
#[cfg(feature = "slug")]
fn scene_vector_paths(primitives: &[crate::Primitive]) -> Vec<crate::types::PlacedVectorPath> {
    primitives
        .iter()
        .filter_map(|p| match p {
            crate::Primitive::VectorPath(placed) => Some(placed.clone()),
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
#[cfg(feature = "slug")]
fn vector_path_paints(paths: &[crate::types::PlacedVectorPath]) -> Vec<PathPaint> {
    let mut paints = Vec::with_capacity(paths.len() * 2);
    for placed in paths {
        if let Some(fill_color) = placed.fill_color {
            paints.push(PathPaint::Fill(AdapterPlacedVectorPath {
                path: (*placed.path).clone(),
                origin_px: placed.origin_px,
                scale_px_per_unit: placed.scale_px_per_unit,
                color: fill_color.to_linear_rgba(),
            }));
        }
        if let Some(stroke) = &placed.stroke {
            paints.push(PathPaint::Stroke(AdapterPlacedStroke {
                path: (*placed.path).clone(),
                stroke: stroke.clone(),
                origin_px: placed.origin_px,
                scale_px_per_unit: placed.scale_px_per_unit,
                color: placed.stroke_color.to_linear_rgba(),
            }));
        }
    }
    paints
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
#[allow(unsafe_code)] // sole FFI seam in the crate — see crate-root `deny` rationale
fn enable_presents_with_transaction(surface: &wgpu::Surface<'static>) {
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

/// Shared `DeviceDescriptor` for the windowed [`Renderer`] and the surfaceless
/// `offscreen::OffscreenRenderer`. Both request the same default-limits,
/// no-extra-features device; factoring it here keeps the reusable device work
/// out of the window-bound path without changing its behavior (#106).
#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn device_descriptor() -> wgpu::DeviceDescriptor<'static> {
    wgpu::DeviceDescriptor {
        label: Some("mikui-wgpu Device"),
        required_features: wgpu::Features::empty(),
        required_limits: wgpu::Limits::default(),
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

/// MSAA capability probe. Returns `preferred` when the swapchain color
/// format advertises support for it, otherwise falls back to `1`. The UI
/// pass has no depth attachment so only the color format matters — the
/// reference also probes the depth format because its scene pass binds
/// depth in the same pipeline.
#[cfg(not(target_arch = "wasm32"))]
fn pick_sample_count(color_flags: wgpu::TextureFormatFeatureFlags, preferred: u32) -> u32 {
    if preferred <= 1 {
        return 1;
    }
    if color_flags.sample_count_supported(preferred) {
        preferred
    } else {
        1
    }
}

/// Build the UI triangle pipeline against `format`, drawing through
/// `fragment_entry_point` — `"fs_ui_triangles"` (pass-through linear) for the
/// standalone path's linear intermediate, or
/// `"fs_ui_triangles_encode_srgb"` for [`embedded::EmbeddedRenderer`] drawing
/// directly into a host target format with no automatic sRGB encode on
/// write. See `ui_triangles.wgsl` for both entry points.
pub(crate) fn build_ui_pipeline(
    device: &wgpu::Device,
    format: wgpu::TextureFormat,
    sample_count: u32,
    fragment_entry_point: &str,
) -> wgpu::RenderPipeline {
    let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
        label: Some("mikui-wgpu UI Shader"),
        source: wgpu::ShaderSource::Wgsl(include_str!("ui_triangles.wgsl").into()),
    });
    let layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
        label: Some("mikui-wgpu UI Pipeline Layout"),
        bind_group_layouts: &[],
        immediate_size: 0,
    });
    let targets = [Some(wgpu::ColorTargetState {
        format,
        blend: Some(wgpu::BlendState::ALPHA_BLENDING),
        write_mask: wgpu::ColorWrites::ALL,
    })];
    device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
        label: Some("mikui-wgpu UI Pipeline"),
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

/// Create the linear-space intermediate color target (`INTERMEDIATE_FORMAT`)
/// every lane composites into. `RENDER_ATTACHMENT` so it can be drawn into and
/// `TEXTURE_BINDING` so the present pass can sample it.
#[cfg(not(target_arch = "wasm32"))]
fn create_intermediate_view(device: &wgpu::Device, width: u32, height: u32) -> wgpu::TextureView {
    let texture = device.create_texture(&wgpu::TextureDescriptor {
        label: Some("mikui-wgpu Linear Intermediate"),
        size: wgpu::Extent3d {
            width: width.max(1),
            height: height.max(1),
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: INTERMEDIATE_FORMAT,
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING,
        view_formats: &[],
    });
    texture.create_view(&wgpu::TextureViewDescriptor::default())
}

#[cfg(not(target_arch = "wasm32"))]
fn create_msaa_color_view(
    device: &wgpu::Device,
    width: u32,
    height: u32,
    sample_count: u32,
) -> Option<wgpu::TextureView> {
    if sample_count <= 1 {
        return None;
    }
    let texture = device.create_texture(&wgpu::TextureDescriptor {
        label: Some("mikui-wgpu UI MSAA Color"),
        size: wgpu::Extent3d {
            width: width.max(1),
            height: height.max(1),
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count,
        dimension: wgpu::TextureDimension::D2,
        // The multisampled attachment resolves into the linear intermediate, so
        // it carries the same linear format.
        format: INTERMEDIATE_FORMAT,
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
        view_formats: &[],
    });
    Some(texture.create_view(&wgpu::TextureViewDescriptor::default()))
}

/// Build the present pipeline (`present.wgsl`) that encodes the linear
/// intermediate onto the surface, returning it with its bind-group layout
/// (intermediate texture + sampler + `encode_srgb` uniform). The pass is always
/// single-sampled — MSAA lives in the intermediate, already resolved by the
/// time the present pass runs.
#[cfg(not(target_arch = "wasm32"))]
fn build_present_pipeline(
    device: &wgpu::Device,
    surface_format: wgpu::TextureFormat,
) -> (wgpu::RenderPipeline, wgpu::BindGroupLayout) {
    let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
        label: Some("mikui-wgpu Present Shader"),
        source: wgpu::ShaderSource::Wgsl(include_str!("present.wgsl").into()),
    });
    let bind_group_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
        label: Some("mikui-wgpu Present Bind Group Layout"),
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
        label: Some("mikui-wgpu Present Pipeline Layout"),
        bind_group_layouts: &[Some(&bind_group_layout)],
        immediate_size: 0,
    });
    let targets = [Some(wgpu::ColorTargetState {
        format: surface_format,
        // Opaque overwrite — the present pass fully replaces the surface.
        blend: None,
        write_mask: wgpu::ColorWrites::ALL,
    })];
    let pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
        label: Some("mikui-wgpu Present Pipeline"),
        layout: Some(&layout),
        vertex: wgpu::VertexState {
            module: &shader,
            entry_point: Some("vs_present"),
            compilation_options: wgpu::PipelineCompilationOptions::default(),
            buffers: &[],
        },
        primitive: wgpu::PrimitiveState::default(),
        depth_stencil: None,
        multisample: wgpu::MultisampleState::default(),
        fragment: Some(wgpu::FragmentState {
            module: &shader,
            entry_point: Some("fs_present"),
            compilation_options: wgpu::PipelineCompilationOptions::default(),
            targets: &targets,
        }),
        multiview_mask: None,
        cache: None,
    });
    (pipeline, bind_group_layout)
}

#[cfg(not(target_arch = "wasm32"))]
fn create_present_sampler(device: &wgpu::Device) -> wgpu::Sampler {
    device.create_sampler(&wgpu::SamplerDescriptor {
        label: Some("mikui-wgpu Present Sampler"),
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

/// The present pass encode flag as a 16-byte uniform (`encode_srgb: u32` +
/// three `u32` pad fields, matching `present.wgsl`'s `PresentFlags`). `1` when
/// the surface is a plain UNORM format and the shader must apply the sRGB
/// OETF; `0` when the surface is sRGB and encodes on write. Split out from
/// [`create_present_flags_buffer`] so `present_flags_uniform_size_matches_wgsl_layout`
/// can check its byte length without a `wgpu::Device`.
#[cfg(not(target_arch = "wasm32"))]
fn present_flags_bytes(surface_is_srgb: bool) -> [u32; 4] {
    let encode_srgb: u32 = if surface_is_srgb { 0 } else { 1 };
    [encode_srgb, 0, 0, 0]
}

/// Fixed for the surface's lifetime. See [`present_flags_bytes`] for the
/// uniform's layout contract.
#[cfg(not(target_arch = "wasm32"))]
fn create_present_flags_buffer(device: &wgpu::Device, surface_is_srgb: bool) -> wgpu::Buffer {
    let data = present_flags_bytes(surface_is_srgb);
    device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
        label: Some("mikui-wgpu Present Flags"),
        contents: bytemuck::cast_slice(&data),
        usage: wgpu::BufferUsages::UNIFORM,
    })
}

#[cfg(not(target_arch = "wasm32"))]
fn create_present_bind_group(
    device: &wgpu::Device,
    layout: &wgpu::BindGroupLayout,
    intermediate_view: &wgpu::TextureView,
    sampler: &wgpu::Sampler,
    flags_buffer: &wgpu::Buffer,
) -> wgpu::BindGroup {
    device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: Some("mikui-wgpu Present Bind Group"),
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
}

impl Vertex {
    const ATTRIBUTES: [wgpu::VertexAttribute; 8] = wgpu::vertex_attr_array![
        0 => Float32x3,
        1 => Float32x4,
        2 => Float32x2,
        3 => Float32x2,
        4 => Float32x4,
        5 => Float32,
        6 => Float32x4,
        7 => Float32,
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
/// composites in. Linearization is now unconditional — the render target is
/// always the linear intermediate ([`INTERMEDIATE_FORMAT`]), never the sRGB
/// surface — so there is no longer a target-format branch. See
/// [`Color::to_linear_rgba`](crate::types::Color::to_linear_rgba).
///
/// #496: also lowers each triangle's [`QuadAA`] into the SDF attributes
/// `fs_ui_triangles`/`fs_ui_triangles_encode_srgb` test against — `local_pos`
/// is computed per vertex (`point` relative to the SDF reference rect's own
/// origin), everything else is constant across a shape's vertices.
pub(crate) fn gui_vertices(triangles: &[GuiTriangle], width: f32, height: f32) -> Vec<Vertex> {
    let width = width.max(1.0);
    let height = height.max(1.0);
    triangles
        .iter()
        .flat_map(|triangle| {
            let color = triangle.color.to_linear_rgba();
            let aa = triangle.aa;
            triangle.points.into_iter().map(move |point| {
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
                    Some(rect) => [point.x - rect.origin.x, point.y - rect.origin.y],
                    None => [0.0, 0.0],
                };
                let rect_size = match rect {
                    Some(rect) => [rect.size.width, rect.size.height],
                    None => [0.0, 0.0],
                };
                Vertex {
                    position: [
                        (point.x / width) * 2.0 - 1.0,
                        1.0 - (point.y / height) * 2.0,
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
                }
            })
        })
        .collect()
}

/// The authored backdrop color (sRGB, a designer-picked dark warm gray),
/// fully opaque. [`clear_color`] linearizes this once for the actual GPU
/// clear value; `WgpuApp` (#506 review round 6) passes this same
/// `crate::types::Color` into `WalkOptions::root_backdrop` so a page-level
/// disabled `Button` dims against what this renderer really clears to,
/// not an unrelated theme token nothing ever paints at the root.
#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn native_clear_color() -> crate::types::Color {
    crate::types::Color::from_srgb(0.09, 0.08, 0.07)
}

/// The authored backdrop color, linearized for the linear intermediate. Kept
/// as an `sRGB` literal and converted once here — the present pass
/// re-encodes it to the surface.
#[cfg(not(target_arch = "wasm32"))]
fn clear_color() -> wgpu::Color {
    let [r, g, b, a] = native_clear_color().to_linear_rgba();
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
    let vertices = gui_vertices(&triangles, width, height);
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

    #[cfg(feature = "slug")]
    #[test]
    fn scene_slug_glyphs_collects_only_slug_primitives_in_order() {
        use mikui_vector2d::Vec2;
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
        assert_eq!(scene_slug_glyphs(&prims), vec![g0, g1]);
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
        assert_eq!(scene_vector_paths(&prims), vec![p0, p1]);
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

        let paints = vector_path_paints(&[fill_and_stroke, fill_only]);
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
        assert!(vector_path_paints(&[nothing]).is_empty());
    }

    #[test]
    fn msaa_pref_is_four_with_graceful_degradation() {
        // #156: MSAA is re-enabled at 4x now that the resolve target is the
        // linear intermediate (no sRGB double-encode risk). Adapters that
        // advertise 4x on INTERMEDIATE_FORMAT get it; others degrade to 1x.
        assert_eq!(MSAA_SAMPLE_COUNT_PREF, 4);
        assert_eq!(
            pick_sample_count(
                wgpu::TextureFormatFeatureFlags::MULTISAMPLE_X4,
                MSAA_SAMPLE_COUNT_PREF
            ),
            4
        );
        assert_eq!(
            pick_sample_count(
                wgpu::TextureFormatFeatureFlags::empty(),
                MSAA_SAMPLE_COUNT_PREF
            ),
            1
        );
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
        assert_eq!(pick_sample_count(flags, 4), 4);
    }

    #[test]
    fn sample_count_falls_back_to_one_when_color_format_lacks_support() {
        let flags = wgpu::TextureFormatFeatureFlags::empty();
        assert_eq!(pick_sample_count(flags, 4), 1);
    }

    #[test]
    fn sample_count_returns_one_when_preferred_is_one_or_zero() {
        let flags = wgpu::TextureFormatFeatureFlags::MULTISAMPLE_X4;
        assert_eq!(pick_sample_count(flags, 1), 1);
        assert_eq!(pick_sample_count(flags, 0), 1);
    }

    #[test]
    fn sample_count_falls_back_when_preferred_is_unsupported_higher_count() {
        let flags = wgpu::TextureFormatFeatureFlags::MULTISAMPLE_X4;
        assert_eq!(pick_sample_count(flags, 8), 1);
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
        let vertices = gui_vertices(&[triangle], 100.0, 100.0);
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
        let vertices = gui_vertices(&[triangle], 800.0, 600.0);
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
        let vertices = gui_vertices(&[triangle], 0.0, 0.0);
        for v in vertices {
            assert!(v.position[0].is_finite());
            assert!(v.position[1].is_finite());
        }
    }

    #[test]
    fn scissor_rect_px_with_no_clip_covers_the_full_target() {
        assert_eq!(
            scissor_rect_px(None, ClipRounding::Outward, 1.0, 1.0, 800, 600),
            Some((0, 0, 800, 600))
        );
    }

    #[test]
    fn scissor_rect_px_converts_logical_to_physical_pixels() {
        let clip = crate::Rect::new(crate::Point::new(10.0, 20.0), crate::Size::new(100.0, 50.0));
        assert_eq!(
            scissor_rect_px(Some(clip), ClipRounding::Outward, 2.0, 2.0, 800, 600),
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
            scissor_rect_px(Some(clip), ClipRounding::Outward, 2.0, 3.0, 800, 600),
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
            scissor_rect_px(Some(past_edge), ClipRounding::Outward, 1.0, 1.0, 800, 600),
            Some((700, 500, 100, 100))
        );

        let negative_origin = crate::Rect::new(
            crate::Point::new(-50.0, -50.0),
            crate::Size::new(100.0, 100.0),
        );
        assert_eq!(
            scissor_rect_px(
                Some(negative_origin),
                ClipRounding::Outward,
                1.0,
                1.0,
                800,
                600
            ),
            Some((0, 0, 50, 50))
        );
    }

    #[test]
    fn scissor_rect_px_returns_none_for_a_clip_entirely_outside_the_target() {
        let outside = crate::Rect::new(
            crate::Point::new(900.0, 900.0),
            crate::Size::new(50.0, 50.0),
        );
        assert_eq!(
            scissor_rect_px(Some(outside), ClipRounding::Outward, 1.0, 1.0, 800, 600),
            None
        );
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
            ClipRounding::Outward,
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
            ClipRounding::Outward,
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
    fn scissor_rect_px_tiles_text_field_editables_real_partition_clips_with_no_overlap_or_gap() {
        // #504 sixth follow-up review, second round (review-reported, not
        // hypothetical): `text_field_editable`'s selection recolor paints
        // five passes, each scissored to a disjoint slice of the plane
        // that meets its neighbors at the real highlight's x0/x1/y0/y1.
        // Floor-near/ceil-far rounding (`ClipRounding::Outward`) means two
        // *independent* rects that share a boundary at a fractional
        // physical position round to *different* physical edges there —
        // the near rect's far edge ceils past the far rect's near edge's
        // floor, so the two scissors overlap by one physical pixel and
        // whichever draws last overpaints the other's ink right at the
        // seam. Snapping `highlight_rect`'s edges to whole logical pixels
        // (`text_field.rs`'s own `.round()`) only closes this at an
        // *integer* device-pixel ratio (1x, 2x, 3x, ...) — at a fractional
        // one (1.25x, 1.5x — the review's own repro) the rounded logical
        // edge still lands on a fractional *physical* coordinate, so the
        // overlap survives. The real fix is `Scene::push_clip_exact`
        // (`ClipRounding::Nearest`): the *same* rounding function applied
        // to the *same* shared boundary value always agrees, regardless of
        // which sibling clip treats it as a near or far edge.
        //
        // Drives the *real* `text_field_editable` (not hand-built rects
        // that can't fail) with a selection chosen so the highlight's raw
        // x1 is fractional, takes the `PushClipExact` rects it actually
        // emits, and asserts every x and y seam among them tiles — with no
        // overlap and no gap — at the identity ratio, an integer ratio,
        // and two fractional ratios (1.25x alone and 1.25x/1.5x combined,
        // per the review's own device-pixel-ratio).
        use crate::components::text_field_editable;
        use crate::text_edit::TextEditState;
        use crate::theme::WgpuTheme;
        use crate::types::Primitive;
        use mikui_text::{BitmapTextSystem, FontId};

        let theme = WgpuTheme::default();
        let text_system = BitmapTextSystem::new();
        let rect = crate::Rect::new(crate::Point::new(10.0, 10.0), crate::Size::new(200.0, 36.0));
        let style = theme.input(true);
        let value = "mikui field value";
        let mut state = TextEditState::new(value);
        state.move_home(false);
        for _ in 0..7 {
            state.move_right(true);
        }

        let mut scene = Scene::new(crate::Size::new(400.0, 200.0));
        text_field_editable(
            &mut scene,
            rect,
            &state,
            style,
            &text_system,
            FontId::BITMAP,
            false,
        );

        let clips: Vec<Rect> = scene
            .primitives
            .iter()
            .filter_map(|p| match p {
                Primitive::PushClipExact(r) => Some(*r),
                _ => None,
            })
            .collect();
        assert_eq!(
            clips.len(),
            5,
            "this repro depends on a real, non-empty selection producing \
             the five-pass partition (left/right/above/below/selected), \
             each pushed via push_clip_exact"
        );

        // Collect every pair of clips that share an *exact* logical
        // boundary — `to_bits()` rather than a tolerance, since both
        // sides of a real shared edge are built from the identical
        // rounded `f32` value (`highlight_rect`'s own edge), not merely
        // close approximations of each other.
        let mut x_seams: Vec<f32> = Vec::new();
        let mut y_seams: Vec<f32> = Vec::new();
        for a in &clips {
            for b in &clips {
                if a.width_end().to_bits() == b.origin.x.to_bits() {
                    x_seams.push(a.width_end());
                }
                if a.height_end().to_bits() == b.origin.y.to_bits() {
                    y_seams.push(a.height_end());
                }
            }
        }
        assert!(
            !x_seams.is_empty() && !y_seams.is_empty(),
            "this repro depends on the five passes sharing real x and y \
             seams (e.g. the selected pass's left edge is the plain-left \
             pass's right edge) — found none, so the tiling check below \
             would vacuously pass"
        );
        // Pin the exact seam counts, not just "non-empty" (#504 sixth
        // follow-up review, second round): `to_bits()` equality silently
        // skips any pair that *should* share a seam but drifted apart by
        // even one ulp — precisely the failure mode this test exists to
        // catch — so a looser "found some" check could pass even while
        // quietly missing a seam a regression broke. 6 x-seams: the
        // plain-left pass's right edge (x=23) matches the above/below/
        // selected passes' left edge (3 pairs), and each of those three
        // passes' right edge (x=64) matches the plain-right pass's left
        // edge (3 pairs). 2 y-seams: the above pass's bottom edge matches
        // the selected pass's top edge, and the selected pass's bottom
        // edge matches the below pass's top edge.
        assert_eq!(
            x_seams.len(),
            6,
            "expected seam count changed — re-check this test's premise"
        );
        assert_eq!(
            y_seams.len(),
            2,
            "expected seam count changed — re-check this test's premise"
        );

        // Premise: at least one shared seam, scaled by the review's own
        // fractional ratio (1.25x), lands on a non-integer physical
        // coordinate — the exact precondition `ClipRounding::Outward`'s
        // floor/ceil disagreement needs. If every seam happened to scale
        // to a whole physical pixel here, the fractional-DPR cases below
        // would pass trivially, proving nothing.
        assert!(
            x_seams
                .iter()
                .chain(&y_seams)
                .any(|s| (s * 1.25).fract().abs() > 0.001),
            "this repro depends on at least one real seam landing on a \
             fractional physical pixel at 1.25x — found none"
        );

        // Proof the bug is real, not merely a premise check on paper:
        // applying the *old* mechanism (`ClipRounding::Outward`,
        // independently per clip) to these exact real seams at the
        // review's own 1.25x ratio does produce a one-physical-pixel
        // overlap for at least one pair — this is the failure the fix
        // below must actually close, confirmed against the real fixture
        // rather than a hand-built repro.
        {
            let target_w = 800;
            let target_h = 400;
            let outward_of = |r: &Rect| {
                scissor_rect_px(
                    Some(*r),
                    ClipRounding::Outward,
                    1.25,
                    1.25,
                    target_w,
                    target_h,
                )
                .unwrap()
            };
            let saw_outward_overlap = clips.iter().any(|a| {
                clips.iter().any(|b| {
                    a.width_end().to_bits() == b.origin.x.to_bits() && {
                        let sa = outward_of(a);
                        let sb = outward_of(b);
                        sa.0 + sa.2 != sb.0
                    }
                })
            });
            assert!(
                saw_outward_overlap,
                "expected `ClipRounding::Outward` applied independently to \
                 these real seams at 1.25x to disagree (the bug this test \
                 guards against) — if it no longer does, the fixture no \
                 longer exercises the reported repro"
            );
        }

        // The regression guard: every pair of clip rects that are
        // adjacent along x or y at the *logical* level (one's edge
        // exactly equals the other's opposite edge) must still be
        // exactly adjacent once both convert to physical scissors via
        // `ClipRounding::Nearest` — the mode `push_clip_exact`'s clips
        // actually get in the real dispatch path — never overlapping,
        // never gapped, at the identity ratio, an integer ratio, and two
        // fractional ratios (uniform and non-uniform per axis). Routed
        // through `apply_clip_primitive` itself (the one real function
        // every dispatch path — `Renderer::render`, `EmbeddedRenderer::
        // render_into`, `capture::draw_images` — now shares), not a
        // direct `scissor_rect_px` call, so this guards the actual
        // `PushClipExact → ClipRounding::Nearest` mapping that function
        // applies, not a hand-rolled stand-in for it.
        for (dpr_x, dpr_y) in [(1.0_f32, 1.0), (2.0, 2.0), (1.25, 1.25), (1.25, 1.5)] {
            let target_w = 800;
            let target_h = 400;
            let scissor_of = |r: &Rect| {
                let mut clip_stack = Vec::new();
                apply_clip_primitive(&Primitive::PushClipExact(*r), &mut clip_stack);
                resolved_scissor(clip_stack.last().copied(), dpr_x, dpr_y, target_w, target_h)
                    .unwrap()
            };
            for a in &clips {
                for b in &clips {
                    if a.width_end().to_bits() == b.origin.x.to_bits() {
                        let sa = scissor_of(a);
                        let sb = scissor_of(b);
                        assert_eq!(
                            sa.0 + sa.2,
                            sb.0,
                            "dpr ({dpr_x}, {dpr_y}): a clip ending at logical \
                             x={} must scissor to a physical rect ending \
                             exactly where the neighbor starting at that \
                             same x begins",
                            a.width_end()
                        );
                    }
                    if a.height_end().to_bits() == b.origin.y.to_bits() {
                        let sa = scissor_of(a);
                        let sb = scissor_of(b);
                        assert_eq!(
                            sa.1 + sa.3,
                            sb.1,
                            "dpr ({dpr_x}, {dpr_y}): a clip ending at logical \
                             y={} must scissor to a physical rect ending \
                             exactly where the neighbor starting at that \
                             same y begins",
                            a.height_end()
                        );
                    }
                }
            }
        }
    }

    /// #504 sixth follow-up review, second round (advisor-caught): the
    /// tiling guarantee above only covers clips with *no* active ancestor.
    /// A `TextField` nested inside a `ScrollArea` scrolled to a fractional
    /// offset is a real composition (`ScrollArea`'s own clip narrows every
    /// child's), and narrowing through `Rect::intersect`-in-logical-space
    /// — the mechanism this round replaced — has a genuine ulp-drift gap:
    /// a narrowed rect's far edge is stored as `origin + size`, and a
    /// later `width_end()` call recomputes it by re-adding, which is not
    /// always bit-identical to the pre-narrowing edge. Confirmed to really
    /// happen (not just theoretically possible) with a direct `f32` sweep
    /// before this test was written: a negative, fractional ancestor
    /// origin combined with a whole-pixel child edge disagrees with the
    /// true edge value in roughly half of a wide sweep of inputs — this
    /// test drives the same shape through the real five-pass partition.
    /// `apply_clip_primitive`'s edge-tracking narrowing closes this:
    /// tracking `(x0, y0, x1, y1)` directly and narrowing with plain
    /// `f32::max`/`min` means the narrowed far edge *is* `min(a, b)`,
    /// never a stored size re-added to an origin, so there is no
    /// reconstruction step left to drift.
    #[test]
    fn scissor_rect_px_tiles_text_field_editables_real_partition_clips_even_nested_under_a_fractional_ancestor_clip(
    ) {
        use crate::components::text_field_editable;
        use crate::text_edit::TextEditState;
        use crate::theme::WgpuTheme;
        use crate::types::Primitive;
        use mikui_text::{BitmapTextSystem, FontId};

        let theme = WgpuTheme::default();
        let text_system = BitmapTextSystem::new();
        let rect = crate::Rect::new(crate::Point::new(10.0, 10.0), crate::Size::new(200.0, 36.0));
        let style = theme.input(true);
        let value = "mikui field value";
        let mut state = TextEditState::new(value);
        state.move_home(false);
        for _ in 0..7 {
            state.move_right(true);
        }

        let mut scene = Scene::new(crate::Size::new(400.0, 200.0));
        text_field_editable(
            &mut scene,
            rect,
            &state,
            style,
            &text_system,
            FontId::BITMAP,
            false,
        );
        let clips: Vec<Rect> = scene
            .primitives
            .iter()
            .filter_map(|p| match p {
                Primitive::PushClipExact(r) => Some(*r),
                _ => None,
            })
            .collect();
        assert_eq!(
            clips.len(),
            5,
            "same precondition as the unnested test above"
        );

        let target_w = 800;
        let target_h = 400;
        // A `ScrollArea`-shaped ancestor clip: fractional and negative
        // origin (as if scrolled past its own top-left), wide/tall enough
        // that it never actually cuts into the highlight itself — only
        // into the five passes' open-ended (`CLIP_MARGIN`) edges, which is
        // where this review round's narrowing happens in practice.
        // These two origins are not arbitrary: a direct sweep (run once,
        // by hand, when this test was written) confirmed the *old*
        // logical-intersect-then-convert mechanism actually disagrees on
        // this exact fixture's real seams at `(-621.65, -1008.45)` (dpr
        // 1.25) — the first is a smaller, "plausible scroll offset"
        // example; the second is the confirmed-failing one.
        for (ancestor_x0, ancestor_y0) in [(-7.3_f32, -3.6), (-621.65, -1008.45)] {
            let ancestor = Rect::new(
                crate::Point::new(ancestor_x0, ancestor_y0),
                crate::Size::new(100_000.0, 100_000.0),
            );
            for (dpr_x, dpr_y) in [(1.25_f32, 1.25), (1.5, 1.5), (1.25, 1.5)] {
                let scissor_of = |r: &Rect| {
                    let mut clip_stack = Vec::new();
                    apply_clip_primitive(&Primitive::PushClip(ancestor), &mut clip_stack);
                    apply_clip_primitive(&Primitive::PushClipExact(*r), &mut clip_stack);
                    resolved_scissor(clip_stack.last().copied(), dpr_x, dpr_y, target_w, target_h)
                        .unwrap()
                };
                let mut x_seam_pairs = 0;
                let mut y_seam_pairs = 0;
                for a in &clips {
                    for b in &clips {
                        if a.width_end().to_bits() == b.origin.x.to_bits() {
                            x_seam_pairs += 1;
                            let sa = scissor_of(a);
                            let sb = scissor_of(b);
                            assert_eq!(
                                sa.0 + sa.2,
                                sb.0,
                                "ancestor ({ancestor_x0}, {ancestor_y0}), dpr \
                                 ({dpr_x}, {dpr_y}): a clip ending at logical \
                                 x={} must still scissor to a physical rect \
                                 ending exactly where the neighbor starting \
                                 at that same x begins, even narrowed under \
                                 a fractional-origin ancestor clip",
                                a.width_end()
                            );
                        }
                        if a.height_end().to_bits() == b.origin.y.to_bits() {
                            y_seam_pairs += 1;
                            let sa = scissor_of(a);
                            let sb = scissor_of(b);
                            assert_eq!(
                                sa.1 + sa.3,
                                sb.1,
                                "ancestor ({ancestor_x0}, {ancestor_y0}), dpr \
                                 ({dpr_x}, {dpr_y}): a clip ending at logical \
                                 y={} must still scissor to a physical rect \
                                 ending exactly where the neighbor starting \
                                 at that same y begins, even narrowed under \
                                 a fractional-origin ancestor clip",
                                a.height_end()
                            );
                        }
                    }
                }
                // Pin the exact seam-pair counts (#504 sixth follow-up
                // review, second round) — same fixture, same counts as
                // the unnested test above (6 x-seam pairs, 2 y-seam
                // pairs) — rather than trusting the loop ran at all:
                // `to_bits()` equality silently skips any pair that
                // *should* share a seam but drifted apart, which is
                // exactly the failure mode this test exists to catch.
                assert_eq!(
                    x_seam_pairs, 6,
                    "ancestor ({ancestor_x0}, {ancestor_y0}), dpr ({dpr_x}, \
                     {dpr_y}): expected seam-pair count changed"
                );
                assert_eq!(
                    y_seam_pairs, 2,
                    "ancestor ({ancestor_x0}, {ancestor_y0}), dpr ({dpr_x}, \
                     {dpr_y}): expected seam-pair count changed"
                );
            }
        }
    }

    #[test]
    fn scissor_rect_px_returns_none_for_a_zero_area_clip() {
        let empty = crate::Rect::new(crate::Point::new(10.0, 10.0), crate::Size::new(0.0, 0.0));
        assert_eq!(
            scissor_rect_px(Some(empty), ClipRounding::Outward, 1.0, 1.0, 800, 600),
            None
        );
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
            scissor_rect_px(
                Some(empty_fractional),
                ClipRounding::Outward,
                1.5,
                1.5,
                800,
                600
            ),
            None
        );
    }

    /// #504 sixth follow-up review, second round (advisor-caught): an
    /// earlier version of `apply_clip_primitive` resolved each push to its
    /// own *physical* scissor box before narrowing against the ancestor,
    /// then intersected the two boxes as integers. That version passed
    /// every test above, but is wrong for a child clip that only *touches*
    /// its ancestor in logical space — one's far edge exactly equal to the
    /// other's near edge, the ordinary case for a clip nested just inside
    /// another's boundary — because `Outward` rounding inflates each box
    /// independently before the shared boundary is ever compared, turning
    /// a logically-disjoint pair into physically-overlapping ones. Narrowing
    /// in logical space first (the actual, current mechanism) must not
    /// regress this: the child here starts exactly where the ancestor ends.
    #[test]
    fn apply_clip_primitive_narrows_a_child_that_only_touches_its_ancestor_to_nothing() {
        use crate::types::Primitive;

        let ancestor =
            crate::Rect::new(crate::Point::new(21.0, 0.0), crate::Size::new(79.0, 100.0));
        let child = crate::Rect::new(crate::Point::new(0.0, 0.0), crate::Size::new(21.0, 100.0));
        let mut clip_stack = Vec::new();
        apply_clip_primitive(&Primitive::PushClip(ancestor), &mut clip_stack);
        apply_clip_primitive(&Primitive::PushClip(child), &mut clip_stack);
        assert_eq!(
            resolved_scissor(clip_stack.last().copied(), 1.25, 1.25, 800, 600),
            None,
            "a child clip that only touches its ancestor (child's far edge \
             == ancestor's near edge, no real overlap) must narrow to \
             nothing, not a spurious 1px sliver from rounding each side's \
             edge independently before comparing them"
        );
    }

    /// #504 sixth follow-up review, second round (advisor-caught, second
    /// time): narrowing a `PushClipExact` (`ClipRounding::Nearest`) pass
    /// against a plain `PushClip` (`ClipRounding::Outward`) ancestor must
    /// round the *ancestor's* edge with `Outward` when that edge is the
    /// binding one — the same way the ancestor's own, unnarrowed scissor
    /// already rounds it — not with the child's `Nearest` just because
    /// `Nearest` belongs to the pushed primitive. `10.3 * 1.25 = 12.875`:
    /// `floor` gives 12, `round` gives 13, so this is a real, observable
    /// one-pixel disagreement, not a theoretical one. Drives the real
    /// `text_field_editable` fixture (not a synthetic rect) nested under
    /// an ancestor whose left edge sits inside the fixture's own
    /// `CLIP_MARGIN`-widened open-ended reach — only the plain-left pass's
    /// own edge extends that far, so only that one clip is actually bound
    /// by the ancestor on this axis; the other four's own edges sit at
    /// the field's real content and would win the comparison regardless
    /// of rounding mode, so checking them here wouldn't test anything.
    #[test]
    fn apply_clip_primitive_rounds_an_ancestors_binding_edge_with_the_ancestors_own_mode() {
        use crate::components::text_field_editable;
        use crate::text_edit::TextEditState;
        use crate::theme::WgpuTheme;
        use crate::types::Primitive;
        use mikui_text::{BitmapTextSystem, FontId};

        let theme = WgpuTheme::default();
        let text_system = BitmapTextSystem::new();
        let rect = crate::Rect::new(crate::Point::new(10.0, 10.0), crate::Size::new(200.0, 36.0));
        let style = theme.input(true);
        let value = "mikui field value";
        let mut state = TextEditState::new(value);
        state.move_home(false);
        for _ in 0..7 {
            state.move_right(true);
        }
        let mut scene = Scene::new(crate::Size::new(400.0, 200.0));
        text_field_editable(
            &mut scene,
            rect,
            &state,
            style,
            &text_system,
            FontId::BITMAP,
            false,
        );
        let clips: Vec<Rect> = scene
            .primitives
            .iter()
            .filter_map(|p| match p {
                Primitive::PushClipExact(r) => Some(*r),
                _ => None,
            })
            .collect();
        assert_eq!(clips.len(), 5, "same precondition as the tests above");

        let target_w = 800;
        let target_h = 400;
        let dpr_x = 1.25_f32;
        let dpr_y = 1.25_f32;
        // Only the "plain-left" pass's own left edge reaches far enough
        // left (via `CLIP_MARGIN`, #504 fifth follow-up review) to be
        // genuinely bound by this ancestor's x=10.3 — the other four
        // passes' own left edges sit at the field's own content (x=23/64,
        // both > 10.3), so their *own* edge would win this comparison
        // regardless of rounding mode, which wouldn't test anything.
        let ancestor = Rect::new(
            crate::Point::new(10.3, -10_000.0),
            crate::Size::new(20_000.0, 20_000.0),
        );
        let bound_clips: Vec<Rect> = clips
            .into_iter()
            .filter(|r| r.origin.x < ancestor.origin.x)
            .collect();
        assert_eq!(
            bound_clips.len(),
            1,
            "expected exactly the open-ended plain-left pass to be bound \
             by this ancestor's left edge — if this count changed, the \
             fixture's geometry changed and this test's premise needs \
             re-checking"
        );
        let ancestor_only_scissor = {
            let mut clip_stack = Vec::new();
            apply_clip_primitive(&Primitive::PushClip(ancestor), &mut clip_stack);
            resolved_scissor(clip_stack.last().copied(), dpr_x, dpr_y, target_w, target_h).unwrap()
        };
        for r in &bound_clips {
            let mut clip_stack = Vec::new();
            apply_clip_primitive(&Primitive::PushClip(ancestor), &mut clip_stack);
            apply_clip_primitive(&Primitive::PushClipExact(*r), &mut clip_stack);
            let scissor =
                resolved_scissor(clip_stack.last().copied(), dpr_x, dpr_y, target_w, target_h)
                    .unwrap();
            assert_eq!(
                scissor.0, ancestor_only_scissor.0,
                "clip {r:?}: narrowed under an ancestor whose left edge is \
                 the binding constraint, this pass's own physical left \
                 edge must equal the ancestor's own physical left edge \
                 (both rounded with the ancestor's `Outward` mode) — not \
                 the child's `Nearest` mode applied to the ancestor's \
                 value, which would disagree by a pixel here (floor(12.875) \
                 = 12 vs round(12.875) = 13) and misalign the field's \
                 clipped content against the scroll boundary clipping it"
            );
        }
    }

    /// #504 sixth follow-up review, second round: the near-edge case above
    /// (`apply_clip_primitive_rounds_an_ancestors_binding_edge_with_the_
    /// ancestors_own_mode`) only exercises `apply_clip_primitive`'s
    /// `narrow_edge` helper with `EdgeDirection::Near` — `EdgeDirection::
    /// Far` has its own, separate comparison and needs its own coverage.
    /// A synthetic child/ancestor pair is enough here: the near-edge test
    /// already proves the mechanism against the real fixture, so this one
    /// isolates the far edge specifically. `300.3 * 1.25 = 375.375`:
    /// `ceil` gives 376, `round` gives 375 — a real, observable one-pixel
    /// disagreement.
    #[test]
    fn apply_clip_primitive_rounds_an_ancestors_binding_far_edge_with_the_ancestors_own_mode() {
        use crate::types::Primitive;

        let dpr_x = 1.25_f32;
        let dpr_y = 1.25_f32;
        let target_w = 800;
        let target_h = 600;
        // Ancestor's right edge (300.3) is tighter than the child's own
        // (10_000.0), so the ancestor wins the far-edge comparison; the
        // ancestor's left edge (-10_000.0) is looser than the child's own
        // (0.0), so the child wins the near-edge comparison — isolating
        // the far edge specifically.
        let ancestor = Rect::new(
            crate::Point::new(-10_000.0, -10_000.0),
            crate::Size::new(10_300.3, 20_000.0),
        );
        let child = Rect::new(
            crate::Point::new(0.0, 0.0),
            crate::Size::new(10_000.0, 100.0),
        );
        let ancestor_only_scissor = {
            let mut clip_stack = Vec::new();
            apply_clip_primitive(&Primitive::PushClip(ancestor), &mut clip_stack);
            resolved_scissor(clip_stack.last().copied(), dpr_x, dpr_y, target_w, target_h).unwrap()
        };
        let narrowed_scissor = {
            let mut clip_stack = Vec::new();
            apply_clip_primitive(&Primitive::PushClip(ancestor), &mut clip_stack);
            apply_clip_primitive(&Primitive::PushClipExact(child), &mut clip_stack);
            resolved_scissor(clip_stack.last().copied(), dpr_x, dpr_y, target_w, target_h).unwrap()
        };
        assert_eq!(
            narrowed_scissor.0 + narrowed_scissor.2,
            ancestor_only_scissor.0 + ancestor_only_scissor.2,
            "narrowed under an ancestor whose right edge is the binding \
             constraint, the child's own physical right edge must equal \
             the ancestor's own physical right edge (both rounded with \
             the ancestor's `Outward` mode) — not the child's `Nearest` \
             mode applied to the ancestor's value, which would disagree \
             by a pixel here (ceil(375.375) = 376 vs round(375.375) = 375)"
        );
    }

    /// #504 sixth follow-up review, third round: the two tests above only
    /// exercise a *strictly* binding ancestor edge. The review's own
    /// repro is a *tied* one — a selection pass that fills its `ScrollArea`
    /// exactly, so the pass's own edge is numerically equal to the
    /// ancestor's, not strictly inside it. Drives the real
    /// `text_field_editable` fixture (same setup as the near-edge test
    /// above): its five clips' real edges include `x0 = 23` (three
    /// passes, the field's own left content edge) — confirmed by
    /// inspection, not assumed — so an ancestor clip whose own left edge
    /// is exactly `23.0` ties with those edges rather than strictly
    /// binding them. Before this round's fix, a tie fell through to the
    /// *child's* own rounding (`ClipRounding::Nearest`) instead of the
    /// ancestor's (`Outward`): `23.0 * 1.25 = 28.75`, `floor` gives 28,
    /// `round` gives 29 — a real, observable one-column gap between a
    /// selection pass and the `ScrollArea` clipping it, not a seam between
    /// two selection passes.
    #[test]
    fn apply_clip_primitive_ties_a_selection_edge_to_its_ancestors_own_rounding_not_the_childs() {
        use crate::components::text_field_editable;
        use crate::text_edit::TextEditState;
        use crate::theme::WgpuTheme;
        use crate::types::Primitive;
        use mikui_text::{BitmapTextSystem, FontId};

        let theme = WgpuTheme::default();
        let text_system = BitmapTextSystem::new();
        let rect = crate::Rect::new(crate::Point::new(10.0, 10.0), crate::Size::new(200.0, 36.0));
        let style = theme.input(true);
        let value = "mikui field value";
        let mut state = TextEditState::new(value);
        state.move_home(false);
        for _ in 0..7 {
            state.move_right(true);
        }
        let mut scene = Scene::new(crate::Size::new(400.0, 200.0));
        text_field_editable(
            &mut scene,
            rect,
            &state,
            style,
            &text_system,
            FontId::BITMAP,
            false,
        );
        let clips: Vec<Rect> = scene
            .primitives
            .iter()
            .filter_map(|p| match p {
                Primitive::PushClipExact(r) => Some(*r),
                _ => None,
            })
            .collect();
        assert_eq!(clips.len(), 5, "same precondition as the tests above");

        let target_w = 800;
        let target_h = 400;
        let dpr_x = 1.25_f32;
        let dpr_y = 1.25_f32;
        let ancestor = Rect::new(
            crate::Point::new(23.0, -10_000.0),
            crate::Size::new(20_000.0, 20_000.0),
        );
        let tied_near_edge: Vec<Rect> = clips
            .iter()
            .copied()
            .filter(|r| r.origin.x == ancestor.origin.x)
            .collect();
        assert_eq!(
            tied_near_edge.len(),
            3,
            "expected exactly three passes whose own left edge coincides \
             with the field's real left content edge (23.0) — if this \
             count changed, the fixture's geometry changed and this \
             test's premise needs re-checking"
        );
        // Note: the plain-left pass's own *right* edge also sits at 23.0
        // (it spans the open-ended margin up to the field's content), but
        // that's a shared boundary *within* the same clip's own rect under
        // this ancestor, not a separate ancestor/child tie worth covering
        // here — narrowing it under this ancestor correctly collapses it
        // to empty (the ancestor's near edge and the pass's own far edge
        // coincide, so there's nothing left of this pass once clipped),
        // which is already covered by
        // `apply_clip_primitive_narrows_a_child_that_only_touches_its_ancestor_to_nothing`.
        // The far-edge tie direction (ancestor's *own* far edge tied with
        // a child's) is covered by the synthetic table test below instead:
        // this fixture's real x edges (23, 64) don't exercise a far-edge
        // rounding disagreement at 1.25x (`23.0 * 1.25 = 28.75` disagrees
        // under floor-vs-round, but *agrees* under ceil-vs-round; `64.0 *
        // 1.25 = 80.0` is an exact integer, no rounding mode disagrees with
        // another there at all) — not independently checked for the y
        // edges, which this test's ancestor never varies.

        let ancestor_only_scissor = {
            let mut clip_stack = Vec::new();
            apply_clip_primitive(&Primitive::PushClip(ancestor), &mut clip_stack);
            resolved_scissor(clip_stack.last().copied(), dpr_x, dpr_y, target_w, target_h).unwrap()
        };
        for r in &tied_near_edge {
            let mut clip_stack = Vec::new();
            apply_clip_primitive(&Primitive::PushClip(ancestor), &mut clip_stack);
            apply_clip_primitive(&Primitive::PushClipExact(*r), &mut clip_stack);
            let scissor =
                resolved_scissor(clip_stack.last().copied(), dpr_x, dpr_y, target_w, target_h)
                    .unwrap();
            assert_eq!(
                scissor.0, ancestor_only_scissor.0,
                "clip {r:?}: tied with the ancestor's own left edge, this \
                 pass's physical left edge must equal the ancestor's own \
                 (both floored, 28) — not the child's `Nearest` mode \
                 applied to the same value, which rounds to 29 and drops \
                 a drawable column"
            );
        }
    }

    /// #504 sixth follow-up review, third round: the real-fixture test
    /// above only exercises one mode pairing (ancestor `Outward` via
    /// `PushClip`, child `Nearest` via `PushClipExact`) because that's the
    /// only pairing `text_field_editable` itself ever produces. This table
    /// drives `apply_clip_primitive` directly with every combination
    /// `Primitive::PushClip`/`PushClipExact` can produce for an
    /// ancestor/child pair tied on a shared edge, including the
    /// combination no real call site reaches today (`PushClip` nested
    /// inside `PushClipExact` — confirmed unreachable by grep: nothing in
    /// this crate ever pushes a plain clip inside a `push_clip_exact`
    /// scope), to pin that the tie rule is genuinely relationship- and
    /// mode-independent: the ancestor's own edge always wins a tie,
    /// regardless of which `ClipRounding` either side carries. Covers both
    /// near and far edges, at a uniform fractional ratio and a non-uniform
    /// one.
    #[test]
    fn apply_clip_primitive_tie_resolution_is_the_same_function_for_every_mode_pairing() {
        use crate::types::Primitive;

        type PushCtor = fn(Rect) -> Primitive;
        let combinations: [(PushCtor, PushCtor, &str); 4] = [
            (Primitive::PushClip, Primitive::PushClip, "Outward/Outward"),
            (
                Primitive::PushClip,
                Primitive::PushClipExact,
                "Outward/Nearest (the review's own repro)",
            ),
            (
                Primitive::PushClipExact,
                Primitive::PushClipExact,
                "Nearest/Nearest",
            ),
            (
                Primitive::PushClipExact,
                Primitive::PushClip,
                "Nearest/Outward (synthetic — no real call site nests a \
                 plain PushClip inside a PushClipExact scope today)",
            ),
        ];
        // A single (dpr_x, dpr_y) pair with *different* ratios on each
        // axis — a non-uniform device-pixel ratio is a real, reachable
        // case (#374), and tying both axes' edges to the same numeric
        // value in one rect pair, rather than retesting x twice, actually
        // exercises the y axis under its own ratio instead of silently
        // reusing the x-axis assertion for it.
        let dpr_x = 1.25_f32;
        let dpr_y = 1.5_f32;
        let target_w = 800;
        let target_h = 800;
        for (ancestor_ctor, child_ctor, label) in combinations {
            // Near edge: ancestor and child tie at x0 = y0 = 23 — chosen
            // so the near-edge check disagrees under both axes' ratios:
            // `23 * 1.25 = 28.75` (floor 28 / round 29) and `23 * 1.5 =
            // 34.5` (floor 34 / round 35). Both span well past each other
            // everywhere else so only this one edge, per axis, is ever in
            // question.
            let ancestor = Rect::new(
                crate::Point::new(23.0, 23.0),
                crate::Size::new(20_000.0, 20_000.0),
            );
            let child = Rect::new(
                crate::Point::new(23.0, 23.0),
                crate::Size::new(10_000.0, 10_000.0),
            );
            let ancestor_only = {
                let mut clip_stack = Vec::new();
                apply_clip_primitive(&ancestor_ctor(ancestor), &mut clip_stack);
                resolved_scissor(clip_stack.last().copied(), dpr_x, dpr_y, target_w, target_h)
                    .unwrap()
            };
            let narrowed = {
                let mut clip_stack = Vec::new();
                apply_clip_primitive(&ancestor_ctor(ancestor), &mut clip_stack);
                apply_clip_primitive(&child_ctor(child), &mut clip_stack);
                resolved_scissor(clip_stack.last().copied(), dpr_x, dpr_y, target_w, target_h)
                    .unwrap()
            };
            assert_eq!(
                narrowed.0, ancestor_only.0,
                "{label}: tied near x edge must resolve to the ancestor's \
                 own physical edge regardless of which side's \
                 `ClipRounding` differs"
            );
            assert_eq!(
                narrowed.1, ancestor_only.1,
                "{label}: tied near y edge (its own ratio, {dpr_y}x) must \
                 resolve to the ancestor's own physical edge regardless of \
                 which side's `ClipRounding` differs"
            );

            // Far edge: same shared-boundary tie, mirrored to x1/y1. Uses
            // 300.3 rather than 23.0 — `23.0 * 1.25 = 28.75` disagrees
            // under floor-vs-round (the near-edge case above) but
            // *agrees* under ceil-vs-round (both give 29), so it wouldn't
            // actually exercise the far-edge branch; `300.3 * 1.25 =
            // 375.375` (ceil 376 / round 375) and `300.3 * 1.5 = 450.45`
            // (ceil 451 / round 450) both disagree, matching the far-edge
            // provenance test above.
            let ancestor_far = Rect::new(
                crate::Point::new(-10_000.0, -10_000.0),
                crate::Size::new(10_300.3, 10_300.3),
            );
            let child_far = Rect::new(
                crate::Point::new(-5_000.0, -5_000.0),
                crate::Size::new(5_300.3, 5_300.3),
            );
            let ancestor_far_only = {
                let mut clip_stack = Vec::new();
                apply_clip_primitive(&ancestor_ctor(ancestor_far), &mut clip_stack);
                resolved_scissor(clip_stack.last().copied(), dpr_x, dpr_y, target_w, target_h)
                    .unwrap()
            };
            let narrowed_far = {
                let mut clip_stack = Vec::new();
                apply_clip_primitive(&ancestor_ctor(ancestor_far), &mut clip_stack);
                apply_clip_primitive(&child_ctor(child_far), &mut clip_stack);
                resolved_scissor(clip_stack.last().copied(), dpr_x, dpr_y, target_w, target_h)
                    .unwrap()
            };
            assert_eq!(
                narrowed_far.0 + narrowed_far.2,
                ancestor_far_only.0 + ancestor_far_only.2,
                "{label}: tied far x edge must resolve to the ancestor's \
                 own physical edge regardless of which side's \
                 `ClipRounding` differs"
            );
            assert_eq!(
                narrowed_far.1 + narrowed_far.3,
                ancestor_far_only.1 + ancestor_far_only.3,
                "{label}: tied far y edge (its own ratio, {dpr_y}x) must \
                 resolve to the ancestor's own physical edge regardless of \
                 which side's `ClipRounding` differs"
            );
        }
    }

    /// #504 sixth follow-up review, third round (advisor-caught, not
    /// fixed in this round — out of the review's own scope, which asked
    /// only to unify *shared-boundary* rounding, not full containment):
    /// a `PushClip` (`Outward`) child *strictly* inside a `PushClipExact`
    /// (`Nearest`) ancestor, with no tied edge, can still exit the
    /// ancestor's own physical box by one pixel — e.g. ancestor x0 = 23.0
    /// rounds to 29 (`round(28.75)`), a child at x0 = 23.1 rounds to 28
    /// (`floor(28.875)`), one pixel *outside* the ancestor. This is a
    /// containment gap, not a shared-boundary rounding gap, and fixing it
    /// would need resolving physical edges at push time and clamping to
    /// the ancestor's own box — out of scope here. Confirmed unreachable
    /// in this crate today (nothing nests a plain `push_clip` inside a
    /// `push_clip_exact` scope — grepped, not assumed), so this test only
    /// pins that containment *does* hold for the three mode pairings that
    /// are reachable, to catch a future regression if that ever changes.
    #[test]
    fn apply_clip_primitive_child_stays_contained_in_its_ancestor_for_every_reachable_mode_pairing()
    {
        use crate::types::Primitive;

        type PushCtor = fn(Rect) -> Primitive;
        let reachable: [(PushCtor, PushCtor, &str); 3] = [
            (Primitive::PushClip, Primitive::PushClip, "Outward/Outward"),
            (
                Primitive::PushClip,
                Primitive::PushClipExact,
                "Outward/Nearest",
            ),
            (
                Primitive::PushClipExact,
                Primitive::PushClipExact,
                "Nearest/Nearest",
            ),
        ];
        let dpr_x = 1.25_f32;
        let dpr_y = 1.25_f32;
        let target_w = 800;
        let target_h = 800;
        let ancestor = Rect::new(
            crate::Point::new(23.0, 0.0),
            crate::Size::new(20_000.0, 800.0),
        );
        // Strictly inside the ancestor on every edge — no tie.
        let child = Rect::new(crate::Point::new(23.5, 100.0), crate::Size::new(1.0, 1.0));
        for (ancestor_ctor, child_ctor, label) in reachable {
            let ancestor_only = {
                let mut clip_stack = Vec::new();
                apply_clip_primitive(&ancestor_ctor(ancestor), &mut clip_stack);
                resolved_scissor(clip_stack.last().copied(), dpr_x, dpr_y, target_w, target_h)
                    .unwrap()
            };
            let narrowed = {
                let mut clip_stack = Vec::new();
                apply_clip_primitive(&ancestor_ctor(ancestor), &mut clip_stack);
                apply_clip_primitive(&child_ctor(child), &mut clip_stack);
                resolved_scissor(clip_stack.last().copied(), dpr_x, dpr_y, target_w, target_h)
                    .unwrap()
            };
            assert!(
                narrowed.0 >= ancestor_only.0,
                "{label}: a child strictly inside its ancestor must not \
                 resolve to a physical left edge left of the ancestor's own"
            );
        }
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
        let vertices = gui_vertices(&[triangle], 1.0, 1.0);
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
        let vertices = gui_vertices(&[triangle], 100.0, 100.0);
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
            color: crate::Color::rgba(1.0, 1.0, 1.0, 1.0),
            aa: QuadAA::Fill { rect, radii },
        };
        let vertices = gui_vertices(&[triangle], 100.0, 100.0);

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
            color: crate::Color::rgba(1.0, 1.0, 1.0, 1.0),
            aa: QuadAA::FillStroke {
                rect,
                radii,
                stroke_color: crate::Color::rgba(0.0, 0.0, 1.0, 1.0),
                stroke_width: 1.5,
            },
        };
        let vertices = gui_vertices(&[triangle], 100.0, 100.0);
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

        let cpu_size = std::mem::size_of_val(&present_flags_bytes(true));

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
}
