//! The scene: what a frame shows, in paint order, as plain data. A tree is
//! lowered to a [`Scene`]; a backend draws it. Nothing here names a GPU, a
//! window or a component.

pub mod backend;
pub mod command;

pub use backend::Backend;

#[cfg(feature = "slug")]
use std::sync::Arc;

use crate::types::*;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Shadow {
    pub rect: Rect,
    pub blur_radius: f32,
    pub spread: f32,
    pub color: Color,
    pub corner_radii: CornerRadii,
    /// Directional offset (#507), in the same logical-px space as `rect`:
    /// positive `offset_x` shifts the cast shadow right, positive
    /// `offset_y` shifts it down — matching CSS `box-shadow`'s
    /// `offset-x`/`offset-y` sign convention, and this crate's own y-down
    /// `Rect`. `0.0, 0.0` (every pre-#507 construction site) reproduces
    /// the old symmetric-expansion-only shape exactly: see
    /// `render::shadow::shadow_vertices`'s own doc for how the offset
    /// shifts the drawn quad and `local_pos` without touching
    /// `shadow.wgsl`'s SDF math at all.
    pub offset_x: f32,
    pub offset_y: f32,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Quad {
    pub rect: Rect,
    pub fill: Color,
    pub corner_radii: CornerRadii,
    pub stroke: Option<Stroke>,
}

/// A real backdrop-blur sample (#187): tells the renderer to blur whatever
/// has already been painted into the frame behind `rect` (not a static
/// texture — the live content up to this point in `Scene::primitives`
/// order) and composite `tint` over the blurred result, clipped to
/// `corner_radii`.
///
/// This is its own [`Primitive`] rather than a `Quad` field because it needs
/// a dedicated render pass (sample the in-progress frame, blur, composite)
/// that the vertex-color triangle pipeline cannot do — see
/// `render::backdrop`. A caller that wants the accessibility "reduce
/// transparency" or a low-quality-mode solid fallback simply never emits
/// this primitive (see `components::glass_panel`'s `GlassMode::Solid` arm),
/// so the fallback path costs exactly what a plain `Quad` costs — no blur
/// pass runs, by construction.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Backdrop {
    pub rect: Rect,
    pub corner_radii: CornerRadii,
    /// Blur strength in logical px (roughly the Gaussian blur's sigma at
    /// 1x). Scales with the frame's device-pixel ratio at draw time, like
    /// every other geometry value in the scene (ADR 0006 §"Viewport units
    /// contract").
    pub blur_radius: f32,
    /// Translucent color mixed over the blurred sample — `tint.a` is the mix
    /// weight (`0.0` = pure blurred backdrop, `1.0` = pure `tint`).
    pub tint: Color,
}

/// Open an offscreen-layer-compositing scope (#533): everything pushed after
/// this, up to the matching [`Primitive::PopLayer`], paints into a
/// transparent scratch layer instead of the live target; at the matching
/// `PopLayer` that whole already-rendered layer composites over the real
/// backdrop in one step — exactly what CSS `opacity: 0.5` does to an
/// element's own (opaque) subtree, and the structural fix issue #533's own
/// "Corrected model" section proposes for a disabled widget's bake, instead
/// of patching each layer's dimming formula against a CPU-predicted
/// backdrop one at a time.
///
/// A marker, not a container (mirrors [`Primitive::PushClip`]/
/// [`Primitive::PopClip`]'s own shape) — the primitives between the two
/// markers are ordinary `Quad`/`Text`/`VectorPath`/etc. primitives at their
/// real, *enabled*-looking colors, so they classify, Slug-expand, and
/// tessellate through every existing path unchanged; only the render
/// pipeline's own pass target is redirected for that span. The standalone
/// renderer supports layers in its linear pipeline. The encoded-UNORM
/// embedded pipeline blends the premultiplied layer over the live target.
/// Native linear embedded targets opt into `EmbeddedRenderer::render_into_with_layers`
/// with a copyable host texture; checked direct-view calls refuse these scopes.
///
/// **Flat and backdrop-free, by contract** (#533 review round 3): a
/// `PushLayer`/`PopLayer` span must never contain another `PushLayer`
/// (no nesting), and must never contain a [`Primitive::Backdrop`] or
/// [`Primitive::BackdropWithShadow`]. Both
/// of `render::Renderer::render`'s own composite passes (the real backdrop
/// blur, and this layer's own) need to simultaneously *sample* and
/// *write* `self.intermediate_view`, so neither can run while the other's
/// own pass is still open, and the dispatch loop that splits `lane_draws`
/// at every such boundary assumes exactly one, un-nested span at a time.
/// Every caller in this crate (`walker::render_button` is the only one
/// today) only ever wraps one flat, backdrop-free `Quad`/`Text` pair, so
/// this is never a real limitation for an actual disabled widget's own
/// chrome — but `Scene::push_layer`/`pop_layer` are public API, so
/// `Renderer::render` validates this contract up front
/// (`validate_layer_primitives`) and returns `MikuiError::rendering`
/// instead of reaching the dispatch loop's own `unreachable!` panics on a
/// scene that violates it.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct DisabledLayerMarker {
    /// The layer's own bounding rect, logical-pixel scene space like every
    /// other geometry value here (ADR 0006 §"Viewport units contract") —
    /// what [`Primitive::PopLayer`]'s composite draw is scissored to
    /// (intersected with whatever clip scope is already active, same rule
    /// [`Primitive::PushClip`] follows). Must contain every primitive pushed
    /// between the two markers; a primitive painting outside it is clipped
    /// away by the composite step even though it drew into the scratch
    /// layer fine.
    pub rect: Rect,
    /// Group opacity applied to the composited layer.
    pub opacity: f32,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Stroke {
    pub color: Color,
    pub width: f32,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Text {
    pub rect: Rect,
    pub content: String,
    pub style: TextStyle,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Icon {
    pub rect: Rect,
    pub icon: IconId,
    pub tint: Color,
}

/// What a modal overlay does to everything painted before it: blur it with a
/// Gaussian, then composite a translucent colour over it, both on
/// sRGB-encoded values as CSS does. Emitted outside any offscreen layer.
///
/// Where the renderer can sample its live target, it does that. Where it
/// cannot (`EmbeddedRenderer::render_into` and the other embedded entry points,
/// and the headless capture), it paints `rect` with `fallback` in scene order:
/// the same dim on a flat page, and no blur.
///
/// The blur honours rectangular clips, not rounded ones.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Scrim {
    pub rect: Rect,
    /// The CSS colour and alpha.
    pub color: Color,
    /// The Gaussian's standard deviation (the CSS `blur()` length), logical px.
    pub sigma: f32,
    /// `color` with its alpha already solved for the target's blend space.
    pub fallback: Color,
}

/// Which format [`ImageSource::Encoded`]'s bytes are in — a wgpu-local
/// mirror of `mikui_runtime::ImageFormat`, the same "renderer keeps its own
/// copy of the tag, `walker.rs` maps between them" shape
/// `theme::ButtonVariant`/`mikui_runtime::ButtonVariant` already establishes
/// (#196).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ImageEncoding {
    Png,
    WebP,
}

/// Where an [`Primitive::Image`]'s pixels come from, resolved to what this
/// crate's renderer needs to draw it — mirrors `mikui_runtime::ImageSource`
/// without depending on that crate's type directly (#196).
#[derive(Debug, Clone, PartialEq)]
pub enum ImageSource {
    /// A GPU texture a host already registered via
    /// `Renderer::register_texture`/`EmbeddedRenderer::register_texture`,
    /// identified by the handle it returned.
    Host(u64),
    /// Still-encoded PNG/WebP bytes (decoded, and the resulting texture
    /// cached, at draw time). `cache_key` identifies the tree node these
    /// bytes came from — stable across frames, since nothing in this issue
    /// mutates an already-built `Image` node's source — so the renderer's
    /// texture cache uploads an unchanged node's pixels at most once.
    Encoded {
        encoding: ImageEncoding,
        bytes: std::sync::Arc<[u8]>,
        cache_key: u64,
    },
    /// Pixels ready to upload: sRGB with straight alpha, row by row from the
    /// top. Used for the pictures of color glyphs.
    Pixels {
        width: u32,
        height: u32,
        rgba: std::sync::Arc<[u8]>,
        /// Names the pixels in the texture store: face, glyph and size.
        cache_key: (mikui_text::FontId, u32, u32),
        /// Multiplies the alpha of the pixels, for translucent text.
        opacity: f32,
    },
}

/// A placed `Image` primitive (#196): `rect` is the laid-out box (what the
/// rounded-corner clip clips to); `uv_min`/`uv_max` already encode the
/// contain/cover fit decision (computed by [`crate::components::fit_uv`])
/// — sampling `rect`'s full area with this UV range reproduces the fit,
/// including `Contain`'s letterbox (a UV coordinate outside `[0, 1]`
/// renders transparent rather than clamping to the edge pixel).
#[derive(Debug, Clone, PartialEq)]
pub struct PlacedImage {
    pub rect: Rect,
    pub uv_min: [f32; 2],
    pub uv_max: [f32; 2],
    pub corner_radii: CornerRadii,
    pub source: ImageSource,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Primitive {
    Shadow(Shadow),
    Quad(Quad),
    Text(Text),
    /// A measured inline run with glyph positions relative to its text box.
    PositionedText {
        run: std::sync::Arc<mikui_text::LayoutRun>,
        origin: Point,
        color: Color,
    },
    Icon(Icon),
    /// GPU-texture or decoded-bytes image content (#196), drawn through its
    /// own textured-quad pipeline — see `render::build_image_pipeline` and
    /// `image.wgsl`. Not feature-gated: texture sampling has no
    /// vector-pipeline dependency, just a dedicated GPU pipeline, the same
    /// unconditional shape [`Primitive::Backdrop`] already has.
    Image(PlacedImage),
    /// Dim and blur what is already painted. See [`Scrim`].
    Scrim(Scrim),
    /// A real backdrop-blur sample (#187). Not feature-gated (unlike
    /// `SlugGlyph`/`VectorPath` below) — glass chrome has no vector-pipeline
    /// dependency, just a dedicated GPU pass. See [`Backdrop`].
    Backdrop(Backdrop),
    /// Sample the backdrop before drawing its own shadow, then composite
    /// the blur over the shadow.
    BackdropWithShadow {
        backdrop: Backdrop,
        shadow: Shadow,
    },
    /// A Slug vector glyph (#66), drawn through the `mikui-wgpu`
    /// coverage pipeline rather than tessellated to triangles. Present only
    /// under the `slug` feature — the variant *is* the scene-level seam #67's
    /// outline text system emits into; the renderer collects these in scene
    /// order and dispatches them on the Slug lane via the ordered command
    /// stream (see [`crate::scene::command`]).
    #[cfg(feature = "slug")]
    SlugGlyph(mikui_vector::PlacedSlugGlyph),
    /// An arbitrary vector path fill and/or stroke (#139), the Sprint 8 Wave 1
    /// scene-level seam parallel to [`Primitive::SlugGlyph`]: consumer
    /// components (button/card/dot, Wave 2 #140-#142) emit this instead of a
    /// triangulated approximation. Drawn through the same `slug` coverage
    /// pipeline, on the ordered command stream (see [`crate::scene::command`]).
    #[cfg(feature = "slug")]
    VectorPath(PlacedVectorPath),
    /// A solid vector fill and its inset border, composited before applying
    /// the transform scope's opacity. Both paths use the fill's placement.
    #[cfg(feature = "slug")]
    VectorPathWithBorder {
        fill: PlacedVectorPath,
        border: Arc<mikui_vector::VectorPath>,
        border_color: Color,
    },
    /// Begin a clip scope (#336): every primitive pushed after this one, up
    /// to the matching [`Primitive::PopClip`], must be scissored to `rect`
    /// — intersected with whatever clip scope is already active, so a
    /// nested scope (e.g. a `ScrollArea` inside another) only ever narrows,
    /// never widens past an ancestor's own bound (see [`Rect::intersect`]).
    /// `rect` is logical-pixel scene space like every other geometry value
    /// here (ADR 0006 §"Viewport units contract"). Carries no geometry to
    /// tessellate on its own — the ordered render path
    /// (`scene::command::RenderLane::Clip`) consumes it to drive the active
    /// GPU scissor rect instead.
    PushClip(Rect),
    /// Begin one of a `TextField`'s five selection-highlight clip scopes
    /// (#504 sixth follow-up review, fourth round), popped by the same
    /// [`Primitive::PopClip`]. Carries the selection's own *unsnapped*
    /// logical `highlight` rect — not a pre-computed sub-rect — so every
    /// pass reads the same four edges and the renderer's own snap
    /// (`scene_rules::snap_to_pixel_center`) can't disagree with itself between
    /// passes. Superseded `Primitive::PushClipExact`'s whole-field
    /// "round every edge to nearest" approach: that conflated two
    /// unrelated relationships — a `TextField` nested inside a
    /// `ScrollArea` (*containment*, where the child must never escape its
    /// ancestor) and these five passes carving up one region (*partition*,
    /// where the pieces must tile exactly) — under one shared rounding
    /// rule, which is what caused this round's own two findings: a nested
    /// clip escaping its ancestor, and selected ink painting past the
    /// highlight boundary. See `render::apply_clip_primitive`'s doc for
    /// the three-rule model ([`Primitive::PushClip`]'s own containment
    /// rule stays unchanged) that replaces it.
    PushSelectionPass(Rect, SelectionPass),
    /// Begin a *rounded* clip scope (#511), popped by the same
    /// [`Primitive::PopClip`] as [`Primitive::PushClip`] — the
    /// `ScrollArea` content-clip counterpart to that plain-rectangle
    /// variant. Containment narrows exactly like `PushClip` (same
    /// [`Rect`]-intersection rule, so nesting inside an ancestor's own
    /// clip — rounded or not — still only ever narrows); `radii` is the
    /// *additional* per-pixel rounded-corner mask the ordered render path
    /// (`render::apply_clip_primitive`'s mask-stack sibling) applies on
    /// top of that rectangular scissor, via a hard per-fragment
    /// signed-distance discard in every pipeline a `ScrollArea`'s content
    /// can paint through — not an anti-aliased coverage ramp: the clip
    /// boundary stays exactly as hard as the plain rectangular scissor
    /// it replaces, so this adds no new blending behavior, just a
    /// rounded *shape* to the existing hard cut. `radii` is already
    /// reduced for the container's own border inset (same
    /// `ScrollAreaViewport::new` computation `rect` itself comes from),
    /// so the mask's corners meet the border's painted inner edge
    /// exactly.
    PushClipRounded(Rect, CornerRadii),
    /// End the most recently opened [`Primitive::PushClip`]/
    /// [`Primitive::PushSelectionPass`]/[`Primitive::PushClipRounded`]
    /// scope.
    PopClip,
    /// Open a per-node transform scope (#267): every primitive pushed after
    /// this one, up to the matching [`Primitive::PopTransform`], is rotated
    /// and uniformly scaled around `pivot` and alpha-multiplied by
    /// `opacity` — *composed* with whatever transform scope is already
    /// active, so a nested scope (a child of an already-rotated container)
    /// cascades on top of its ancestor's, the same CSS `transform`
    /// semantics `mikui-web`'s DOM backend gets for free. `pivot` is the
    /// pushing node's own laid-out rect center, in the same flat,
    /// pre-transform logical-pixel space every other geometry value here
    /// uses — layout has no notion of rotation, so every node's rect is
    /// computed as if nothing were rotated, and the composition below is
    /// what actually places it. Carries no geometry to tessellate on its
    /// own, same shape as [`Primitive::PushClip`] — see
    /// [`crate::scene::command::RenderLane::Transform`] and
    /// `scene_rules::apply_transform_primitive` for how the ordered render path
    /// turns this into the active [`ActiveTransform`] a drawable lane reads.
    ///
    /// Emitted only when a node's own [`mikui_runtime::Transform`] is not
    /// [`mikui_runtime::Transform::is_identity`] — an untransformed tree
    /// pushes none of these, so it costs nothing beyond the identity check
    /// `walker::walk_node` already has to do.
    PushTransform(NodeTransform),
    /// End the most recently opened [`Primitive::PushTransform`] scope.
    PopTransform,
    /// Open an offscreen-layer-compositing scope (#533). See
    /// [`DisabledLayerMarker`]'s own doc for the full contract.
    PushLayer(DisabledLayerMarker),
    /// Close the most recently opened [`Primitive::PushLayer`] scope,
    /// compositing everything painted since over the real backdrop at
    /// shadcn's `disabled:opacity-50` group opacity. See
    /// [`DisabledLayerMarker`]'s own doc.
    PopLayer,
}

/// The local (not yet composed with an ancestor's) rotation/scale/opacity a
/// single [`Primitive::PushTransform`] carries — straight off a node's own
/// [`mikui_runtime::Transform`], plus the pivot point to rotate/scale
/// around. `Copy`: pushing one of these costs no allocation, unlike a
/// primitive-wrapping design would (see #267's PR description for why that
/// alternative was rejected).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct NodeTransform {
    /// The node's own laid-out rect center, logical pixels.
    pub pivot: Point,
    /// Radians, clockwise-positive — see [`mikui_runtime::Transform`].
    pub rotation: f32,
    /// Uniform scale factor around `pivot`.
    pub scale: f32,
    /// Alpha multiplier, expected in `[0.0, 1.0]` (the
    /// [`mikui_runtime::AppTree`] setters already clamp it there).
    pub opacity: f32,
}

/// The fully-composed transform in effect for whatever primitive range is
/// being drawn (#267) — the per-node-local [`NodeTransform`] a
/// [`Primitive::PushTransform`] carries, composed with every ancestor scope
/// still open, the same role `crate::render::ActiveClip` plays for
/// nested clip scopes. `scene_rules::apply_transform_primitive` pushes/pops a
/// stack of these as the ordered render path visits
/// [`Primitive::PushTransform`]/[`Primitive::PopTransform`] markers.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ActiveTransform {
    pub affine: Affine2,
    pub opacity: f32,
}

impl ActiveTransform {
    pub const IDENTITY: Self = Self {
        affine: Affine2::IDENTITY,
        opacity: 1.0,
    };

    /// Compose this (already-active, possibly-ancestor-composed) transform
    /// with `local`'s own rotation/scale/opacity, in that nesting order —
    /// see [`Affine2::compose`].
    pub fn compose_local(&self, local: NodeTransform) -> Self {
        Self {
            affine: self.affine.compose(&Affine2::around_pivot(
                local.pivot,
                local.rotation,
                local.scale,
            )),
            opacity: self.opacity * local.opacity,
        }
    }
}

/// Which of a `TextField`'s five selection-highlight passes a
/// [`Primitive::PushSelectionPass`] opens — see that variant's doc and
/// `render::apply_clip_primitive`'s three-rule model. All five carry the
/// *same* `highlight` rect; only this tag picks which slice of the
/// ancestor's own box the pass clips to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SelectionPass {
    /// Everything left of the highlight's snapped left edge, full height.
    PlainLeft,
    /// Everything right of the highlight's snapped right edge, full height.
    PlainRight,
    /// Above the highlight's snapped top edge, within its snapped x-range.
    Top,
    /// Below the highlight's snapped bottom edge, within its snapped
    /// x-range.
    Bottom,
    /// Exactly the highlight's own snapped box.
    Selected,
}

/// An arbitrary [`mikui_vector::VectorPath`] fill and/or stroke, placed
/// on screen (#139). Parallels [`PlacedSlugGlyph`](mikui_vector::PlacedSlugGlyph) ---
/// `path` is `Arc`-shared so re-pushing the same primitive across frames (a
/// component's steady-state scene) only bumps a refcount at the *scene*
/// level, never re-clones the path geometry there; the renderer still copies
/// the geometry once per frame when lowering to the adapter's own
/// `PlacedVectorPath`/`PlacedStroke` (#138's public types, which own their
/// geometry rather than sharing it). The placement (`origin_px` /
/// `scale_px_per_unit`) matches the Slug glyph lane so a path scales with
/// zoom exactly like a glyph.
///
/// `stroke` and `fill_color` combine independently:
/// - `stroke: None` --- fill only, painted with `fill_color` (must be `Some`).
/// - `stroke: Some`, `fill_color: None` --- stroke only, painted with
///   `stroke_color`.
/// - `stroke: Some`, `fill_color: Some` --- fill *and* stroke, each with its
///   own color (`fill_color` for the fill, `stroke_color` for the outline).
/// - Both `stroke` and `fill_color` `None` paints nothing; the renderer skips
///   it rather than treating it as an error.
///
/// Scope decision (#139): the issue's original sketch of this struct had no
/// stroke color field, but Sprint 8 plan v2 §2.2 is explicit that `Stroke` is
/// `mikui_vector::Stroke`'s cap/join/dash descriptor (held "alongside"
/// `VectorPath`, not embedding a color) and that Sprint 8 "ships solid-color
/// fill + solid-color stroke" --- a stroke needs a paint color independent of
/// `fill_color` to satisfy that. `stroke_color` is the one field this struct
/// adds beyond the issue's sketch to close that gap; it is read only when
/// `stroke` is `Some`. `stroke.width_px` and the adapter's `scale_px_per_unit`
/// placement scaling are unchanged from `mikui_vector::PlacedStroke` ---
/// no local reinterpretation of stroke units here.
#[cfg(feature = "slug")]
#[derive(Debug, Clone, PartialEq)]
pub struct PlacedVectorPath {
    /// The backend-neutral fill/stroke-centreline geometry.
    pub path: Arc<mikui_vector::VectorPath>,
    /// How to paint the path's outline (width, caps, joins, dash), or `None`
    /// for fill-only.
    pub stroke: Option<mikui_vector::Stroke>,
    /// The stroke's paint color. Ignored when `stroke` is `None`.
    pub stroke_color: Color,
    /// The fill color, or `None` for stroke-only.
    pub fill_color: Option<Color>,
    /// Screen-pixel position (y-down) of the path's origin `(0, 0)`.
    pub origin_px: [f32; 2],
    /// Pixels per path unit (placement scale).
    pub scale_px_per_unit: f32,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Scene {
    pub viewport: Size,
    pub primitives: Vec<Primitive>,
}

impl Scene {
    pub fn new(viewport: Size) -> Self {
        Self {
            viewport,
            primitives: Vec::new(),
        }
    }

    pub fn push(&mut self, primitive: Primitive) {
        self.primitives.push(primitive);
    }

    /// Open a clip scope (#336): see [`Primitive::PushClip`].
    pub fn push_clip(&mut self, rect: Rect) {
        self.push(Primitive::PushClip(rect));
    }

    /// Open one of a `TextField`'s five selection-highlight clip scopes:
    /// see [`Primitive::PushSelectionPass`].
    pub fn push_selection_pass(&mut self, highlight: Rect, pass: SelectionPass) {
        self.push(Primitive::PushSelectionPass(highlight, pass));
    }

    /// Open a rounded clip scope (#511): see [`Primitive::PushClipRounded`].
    pub fn push_clip_rounded(&mut self, rect: Rect, radii: CornerRadii) {
        self.push(Primitive::PushClipRounded(rect, radii));
    }

    /// Close the most recently opened [`Scene::push_clip`]/
    /// [`Scene::push_selection_pass`]/[`Scene::push_clip_rounded`] scope.
    pub fn pop_clip(&mut self) {
        self.push(Primitive::PopClip);
    }

    /// Open a per-node transform scope (#267): see
    /// [`Primitive::PushTransform`].
    pub fn push_transform(&mut self, transform: NodeTransform) {
        self.push(Primitive::PushTransform(transform));
    }

    /// Close the most recently opened [`Scene::push_transform`] scope.
    pub fn pop_transform(&mut self) {
        self.push(Primitive::PopTransform);
    }

    /// Open an offscreen-layer-compositing scope (#533): see
    /// [`Primitive::PushLayer`]/[`DisabledLayerMarker`].
    pub fn push_layer(&mut self, rect: Rect) {
        self.push_layer_with_opacity(rect, crate::components::DISABLED_CSS_ALPHA_FACTOR);
    }

    /// Open a layer using an explicit group opacity in the range `0.0..=1.0`.
    pub fn push_layer_with_opacity(&mut self, rect: Rect, opacity: f32) {
        self.push(Primitive::PushLayer(DisabledLayerMarker { rect, opacity }));
    }

    /// Close the most recently opened [`Scene::push_layer`] scope.
    pub fn pop_layer(&mut self) {
        self.push(Primitive::PopLayer);
    }

    pub fn shadow(&mut self, shadow: Shadow) {
        self.push(Primitive::Shadow(shadow));
    }

    pub fn quad(&mut self, quad: Quad) {
        self.push(Primitive::Quad(quad));
    }

    pub fn backdrop(&mut self, backdrop: Backdrop) {
        self.push(Primitive::Backdrop(backdrop));
    }

    pub fn text(&mut self, text: Text) {
        self.push(Primitive::Text(text));
    }

    pub fn icon(&mut self, icon: Icon) {
        self.push(Primitive::Icon(icon));
    }

    pub fn image(&mut self, image: PlacedImage) {
        self.push(Primitive::Image(image));
    }

    /// Record a Slug vector glyph (#66) at its scene position. The glyph draws
    /// on the Slug lane in the order it was pushed relative to other
    /// primitives. Available only under the `slug` feature.
    #[cfg(feature = "slug")]
    pub fn slug_glyph(&mut self, glyph: mikui_vector::PlacedSlugGlyph) {
        self.push(Primitive::SlugGlyph(glyph));
    }

    /// Record an arbitrary vector path fill/stroke (#139) at its scene
    /// position. Draws on the same Slug lane as [`Scene::slug_glyph`], in the
    /// order it was pushed relative to other primitives. Available only under
    /// the `slug` feature.
    #[cfg(feature = "slug")]
    pub fn vector_path(&mut self, path: PlacedVectorPath) {
        self.push(Primitive::VectorPath(path));
    }
}

// A scene is plain data: it may be built on one thread and drawn on another,
// and read from several at once. This must hold with and without Slug; the
// build fails here if a primitive ever carries something bound to a thread.
const _: () = {
    const fn sendable_and_shareable<T: Send + Sync>() {}
    sendable_and_shareable::<Scene>();
    sendable_and_shareable::<Primitive>();
};
