//! Shared GUI data types.
//!
//! These are pure data: geometry primitives, text/font handles, layout inputs,
//! and the generic hit-testing contract. Nothing here depends on the render
//! backend or on product-specific domain types, so the whole module can be shared
//! between native, web, and future backend shells.

use std::fmt;
#[cfg(feature = "slug")]
use std::sync::Arc;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Point {
    pub x: f32,
    pub y: f32,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Size {
    pub width: f32,
    pub height: f32,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Rect {
    pub origin: Point,
    pub size: Size,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Insets {
    pub left: f32,
    pub top: f32,
    pub right: f32,
    pub bottom: f32,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CornerRadii {
    pub top_left: f32,
    pub top_right: f32,
    pub bottom_right: f32,
    pub bottom_left: f32,
}

/// An RGBA color, authored in **sRGB perceptual space** (a designer-picked
/// shade, `0.0..=1.0` per channel; alpha is a linear coverage weight, never
/// gamma-encoded).
///
/// # Color-space contract (ADR 0006 §"Color space + blending")
///
/// mikui renders in **linear space**: the render pass composites into a linear
/// intermediate framebuffer and a final present pass encodes linear → sRGB at
/// the surface boundary. Every `Color` value is therefore converted to linear
/// exactly once, at that boundary, via [`Color::to_linear_rgba`]. Callers keep
/// authoring perceptual colors (`Color::rgb` / `Color::from_srgb`); they never
/// pre-linearize by hand, and no color literal in the tree stores linear
/// channels (the color-literal audit confirmed all are sRGB perceptual, alpha
/// linear). Blending in the wrong (sRGB-encoded) space — the pre-Sprint-8 bug
/// this contract closes — darkened partial-coverage edges on anti-aliased text.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Color {
    pub r: f32,
    pub g: f32,
    pub b: f32,
    pub a: f32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct FontFaceId(pub u64);

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct IconId(pub u64);

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct GlyphKey {
    pub font: FontFaceId,
    pub glyph_index: u32,
    pub px_per_em: u16,
    pub subpixel_bin: u8,
}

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

/// Open an offscreen-layer-compositing scope (#558 vibrancy review round
/// 8): everything pushed after this, up to the matching
/// [`Primitive::PopLayer`], paints into a transparent scratch layer
/// instead of the live target; at the matching `PopLayer` that whole
/// already-rendered layer composites over the real backdrop in one step
/// — exactly what CSS `opacity` does to an element's own (opaque)
/// subtree, and the fix the round-8 review's own design hint proposes
/// for a disabled control's chrome, instead of baking a dimmed color into
/// each overlapping primitive independently (which compounds coverage
/// wherever two of them overlap — a disabled `Button`'s label over its
/// own fill, a disabled `TextField`'s value text over its own fill — and
/// double-counts the real backdrop whenever that backdrop is itself
/// translucent, e.g. a vibrant window).
///
/// A marker, not a container (mirrors [`Primitive::PushClip`]/
/// [`Primitive::PopClip`]'s own shape) — the primitives between the two
/// markers are ordinary `Quad`/`Text`/etc. primitives at their real,
/// *enabled*-looking colors, so they classify and tessellate through
/// every existing path unchanged; only the render pipeline's own pass
/// target is redirected for that span. Native-only: `render::embedded::
/// EmbeddedRenderer` has no offscreen-texture/frame-sampling capability
/// to run this with, so it treats both markers as a no-op and draws the
/// primitives between them directly, at their enabled look, with no
/// dimming applied — callers must not push this pair for a scene an
/// `EmbeddedRenderer`-backed host will draw; see
/// `crate::walker::WalkOptions::supports_disabled_layers`.
///
/// **Exactly one layer span open at a time, never nested, never
/// containing a [`Primitive::Backdrop`]** (#558 vibrancy review round 10,
/// Finding 2) — matching this marker's only real caller: a disabled
/// control's own single, flat fill/stroke/label span, which has neither.
/// The real `Renderer` finds a `PushLayer`'s matching `PopLayer` by
/// scanning forward for the next one, and renders every primitive in
/// between through the same non-recursive, single-segment path
/// `Backdrop` itself uses — a second, nested `PushLayer` in that span
/// would be mistaken for a plain draw and panic deep in the renderer
/// (`LaneDraw::clip`'s own `unreachable!`), not here, with no indication
/// of which scene construction caused it; likewise a `Backdrop` in that
/// span has nothing of its own to sample (the scratch layer, unlike the
/// live target, was never painted with anything to blur). [`Scene::
/// push_layer`]/[`Scene::pop_layer`]/[`Scene::backdrop`] enforce this
/// contract themselves — with a clear panic at the actual misuse site —
/// rather than letting a scene that violates it reach the renderer at
/// all.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct DisabledLayerMarker {
    /// The layer's own bounding rect, logical-pixel scene space like
    /// every other geometry value here (ADR 0006 §"Viewport units
    /// contract") — what [`Primitive::PopLayer`]'s composite draw is
    /// scissored to (intersected with whatever clip scope is already
    /// active, same rule [`Primitive::PushClip`] follows). Must contain
    /// every primitive pushed between the two markers; a primitive
    /// painting outside it is clipped away by the composite step even
    /// though it drew into the scratch layer fine.
    pub rect: Rect,
    /// The CSS group-opacity factor this layer's children are dimmed by
    /// at composite time — carried per-call rather than a single shared
    /// renderer-side constant, since different disabled controls author
    /// different factors (e.g. a disabled `Button`'s own
    /// `DISABLED_CSS_ALPHA_FACTOR`, `0.5`, vs. a disabled `TextField`'s
    /// own `DISABLED_ALPHA_FACTOR`, `0.45`) — baking one in at the
    /// render-pipeline level would silently apply the wrong factor to
    /// whichever caller didn't happen to match it.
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
    Icon(Icon),
    /// GPU-texture or decoded-bytes image content (#196), drawn through its
    /// own textured-quad pipeline — see `render::build_image_pipeline` and
    /// `image.wgsl`. Not feature-gated: texture sampling has no
    /// vector-pipeline dependency, just a dedicated GPU pipeline, the same
    /// unconditional shape [`Primitive::Backdrop`] already has.
    Image(PlacedImage),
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
    /// A Slug vector glyph (#66), drawn through the `mikui-vector2d-wgpu`
    /// coverage pipeline rather than tessellated to triangles. Present only
    /// under the `slug` feature — the variant *is* the scene-level seam #67's
    /// outline text system emits into; the renderer collects these in scene
    /// order and dispatches them on the Slug lane via the ordered command
    /// stream (see [`crate::render_command`]).
    #[cfg(feature = "slug")]
    SlugGlyph(mikui_vector2d_wgpu::PlacedSlugGlyph),
    /// An arbitrary vector path fill and/or stroke (#139), the Sprint 8 Wave 1
    /// scene-level seam parallel to [`Primitive::SlugGlyph`]: consumer
    /// components (button/card/dot, Wave 2 #140-#142) emit this instead of a
    /// triangulated approximation. Drawn through the same `slug` coverage
    /// pipeline, on the ordered command stream (see [`crate::render_command`]).
    #[cfg(feature = "slug")]
    VectorPath(PlacedVectorPath),
    /// Begin a clip scope (#336): every primitive pushed after this one, up
    /// to the matching [`Primitive::PopClip`], must be scissored to `rect`
    /// — intersected with whatever clip scope is already active, so a
    /// nested scope (e.g. a `ScrollArea` inside another) only ever narrows,
    /// never widens past an ancestor's own bound (see [`Rect::intersect`]).
    /// `rect` is logical-pixel scene space like every other geometry value
    /// here (ADR 0006 §"Viewport units contract"). Carries no geometry to
    /// tessellate on its own — the ordered render path
    /// (`render_command::RenderLane::Clip`) consumes it to drive the active
    /// GPU scissor rect instead.
    PushClip(Rect),
    /// Begin one of a `TextField`'s five selection-highlight clip scopes
    /// (#504 sixth follow-up review, fourth round), popped by the same
    /// [`Primitive::PopClip`]. Carries the selection's own *unsnapped*
    /// logical `highlight` rect — not a pre-computed sub-rect — so every
    /// pass reads the same four edges and the renderer's own snap
    /// (`render::snap_to_pixel_center`) can't disagree with itself between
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
    /// [`crate::render_command::RenderLane::Transform`] and
    /// `render::apply_transform_primitive` for how the ordered render path
    /// turns this into the active [`ActiveTransform`] a drawable lane reads.
    ///
    /// Emitted only when a node's own [`mikui_runtime::Transform`] is not
    /// [`mikui_runtime::Transform::is_identity`] — an untransformed tree
    /// pushes none of these, so it costs nothing beyond the identity check
    /// `walker::walk_node` already has to do.
    PushTransform(NodeTransform),
    /// End the most recently opened [`Primitive::PushTransform`] scope.
    PopTransform,
    /// Open an offscreen-layer-compositing scope (#558 vibrancy review
    /// round 8). See [`DisabledLayerMarker`]'s own doc for the full
    /// contract.
    PushLayer(DisabledLayerMarker),
    /// Close the most recently opened [`Primitive::PushLayer`] scope,
    /// compositing everything painted since over the real backdrop at
    /// group opacity. See [`DisabledLayerMarker`]'s own doc.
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

/// A 2D affine map in logical-pixel space: `x' = a*x + c*y + tx`,
/// `y' = b*x + d*y + ty` — the rotation/scale half of [`ActiveTransform`].
/// Composing two of these (via [`Affine2::compose`]) is how nested
/// `Primitive::PushTransform` scopes cascade (#267): a child's own rotation
/// is defined in its parent's *already-transformed* space, the same way a
/// nested CSS `transform` composes.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Affine2 {
    pub a: f32,
    pub b: f32,
    pub c: f32,
    pub d: f32,
    pub tx: f32,
    pub ty: f32,
}

impl Affine2 {
    pub const IDENTITY: Self = Self {
        a: 1.0,
        b: 0.0,
        c: 0.0,
        d: 1.0,
        tx: 0.0,
        ty: 0.0,
    };

    /// Rotate by `rotation` radians (clockwise-positive) and uniformly
    /// scale by `scale`, anchored at `pivot` rather than the origin — a
    /// point exactly at `pivot` maps to itself.
    pub fn around_pivot(pivot: Point, rotation: f32, scale: f32) -> Self {
        let (sin, cos) = rotation.sin_cos();
        let a = cos * scale;
        let b = sin * scale;
        let c = -sin * scale;
        let d = cos * scale;
        // p' = R*S*(p - pivot) + pivot = R*S*p + (pivot - R*S*pivot).
        let tx = pivot.x - (a * pivot.x + c * pivot.y);
        let ty = pivot.y - (b * pivot.x + d * pivot.y);
        Self { a, b, c, d, tx, ty }
    }

    /// Compose `self` *after* `inner`: a point transformed by `inner`
    /// first, then by `self` — i.e. `self.compose(inner).apply(p) ==
    /// self.apply(inner.apply(p))`. This is the order a child's local
    /// transform (`inner`) composes under an already-active ancestor
    /// transform (`self`): the child's own rotation happens in the
    /// ancestor's space, then the ancestor's own transform carries the
    /// result the rest of the way.
    pub fn compose(&self, inner: &Self) -> Self {
        Self {
            a: self.a * inner.a + self.c * inner.b,
            b: self.b * inner.a + self.d * inner.b,
            c: self.a * inner.c + self.c * inner.d,
            d: self.b * inner.c + self.d * inner.d,
            tx: self.a * inner.tx + self.c * inner.ty + self.tx,
            ty: self.b * inner.tx + self.d * inner.ty + self.ty,
        }
    }

    pub fn apply(&self, p: Point) -> Point {
        Point::new(
            self.a * p.x + self.c * p.y + self.tx,
            self.b * p.x + self.d * p.y + self.ty,
        )
    }

    /// The axis-aligned bounding box of `rect`'s four corners after
    /// `apply`. A GPU scissor rect can only ever be axis-aligned, so a
    /// `Primitive::PushClip` under an active rotation cannot clip to the
    /// exact rotated parallelogram — this is the documented, disclosed
    /// fallback: the tightest axis-aligned box that still contains it.
    /// Under a pure scale (the common case — no rotation), this is exact,
    /// not an approximation: a scaled rect's own corners are already
    /// axis-aligned.
    pub fn transform_rect_bounds(&self, rect: Rect) -> Rect {
        let corners = [
            self.apply(rect.origin),
            self.apply(Point::new(rect.width_end(), rect.origin.y)),
            self.apply(Point::new(rect.origin.x, rect.height_end())),
            self.apply(Point::new(rect.width_end(), rect.height_end())),
        ];
        let x0 = corners.iter().map(|p| p.x).fold(f32::INFINITY, f32::min);
        let x1 = corners
            .iter()
            .map(|p| p.x)
            .fold(f32::NEG_INFINITY, f32::max);
        let y0 = corners.iter().map(|p| p.y).fold(f32::INFINITY, f32::min);
        let y1 = corners
            .iter()
            .map(|p| p.y)
            .fold(f32::NEG_INFINITY, f32::max);
        Rect::new(Point::new(x0, y0), Size::new(x1 - x0, y1 - y0))
    }
}

/// The fully-composed transform in effect for whatever primitive range is
/// being drawn (#267) — the per-node-local [`NodeTransform`] a
/// [`Primitive::PushTransform`] carries, composed with every ancestor scope
/// still open, the same role `crate::render::ActiveClip` plays for
/// nested clip scopes. `render::apply_transform_primitive` pushes/pops a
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

/// An arbitrary [`mikui_vector2d_wgpu::VectorPath`] fill and/or stroke, placed
/// on screen (#139). Parallels [`PlacedSlugGlyph`](mikui_vector2d_wgpu::PlacedSlugGlyph) ---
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
/// `mikui_vector2d::Stroke`'s cap/join/dash descriptor (held "alongside"
/// `VectorPath`, not embedding a color) and that Sprint 8 "ships solid-color
/// fill + solid-color stroke" --- a stroke needs a paint color independent of
/// `fill_color` to satisfy that. `stroke_color` is the one field this struct
/// adds beyond the issue's sketch to close that gap; it is read only when
/// `stroke` is `Some`. `stroke.width_px` and the adapter's `scale_px_per_unit`
/// placement scaling are unchanged from `mikui_vector2d_wgpu::PlacedStroke` ---
/// no local reinterpretation of stroke units here.
#[cfg(feature = "slug")]
#[derive(Debug, Clone, PartialEq)]
pub struct PlacedVectorPath {
    /// The backend-neutral fill/stroke-centreline geometry.
    pub path: Arc<mikui_vector2d_wgpu::VectorPath>,
    /// How to paint the path's outline (width, caps, joins, dash), or `None`
    /// for fill-only.
    pub stroke: Option<mikui_vector2d_wgpu::Stroke>,
    /// The stroke's paint color. Ignored when `stroke` is `None`.
    pub stroke_color: Color,
    /// The fill color, or `None` for stroke-only.
    pub fill_color: Option<Color>,
    /// Screen-pixel position (y-down) of the path's origin `(0, 0)`.
    pub origin_px: [f32; 2],
    /// Pixels per path unit (placement scale).
    pub scale_px_per_unit: f32,
}

/// Generic motion primitive emitted by atoms like `dot`. The renderer
/// interprets the kind into per-frame animation behaviour (alpha pulse,
/// rotation, …); the static [`Primitive`] list keeps a stationary
/// representation so headless / golden-image tests stay stable.
///
/// `None` is the resting value — atoms only push an instance into
/// [`Scene::animations`] when the kind is non-`None`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
#[non_exhaustive]
pub enum DotAnimation {
    #[default]
    None,
    Pulse,
    PulseUrgent,
    Spin,
}

/// One active animation in a [`Scene`]. The renderer keys per-frame motion
/// off `kind`, anchored at `center` with `radius` for amplitude.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct DotAnimationInstance {
    pub center: Point,
    pub radius: f32,
    pub kind: DotAnimation,
}

#[derive(Debug, Clone)]
pub struct Scene {
    pub viewport: Size,
    pub primitives: Vec<Primitive>,
    pub animations: Vec<DotAnimationInstance>,
    /// Caches `Scene::in_layer`'s own last answer plus how much of
    /// `primitives` it had already scanned to reach it (#558 vibrancy
    /// review round 15, Finding 3) — purely an internal bookkeeping
    /// optimization, deliberately excluded from this type's own
    /// hand-written [`PartialEq`] impl below (two scenes with identical
    /// `viewport`/`primitives`/`animations` must compare equal regardless
    /// of whether either one happens to have already primed this cache).
    in_layer: bool,
    in_layer_scanned_len: usize,
}

/// Compares only the fields that describe this scene's actual rendered
/// content — never `Scene::in_layer`/`Scene::in_layer_scanned_len`, which
/// are a pure performance cache with no semantic meaning of their own
/// (#558 vibrancy review round 15, Finding 3's own fix: deriving
/// `PartialEq` across every field, as this type used to, would make two
/// otherwise-identical scenes compare unequal purely because one of them
/// happened to call a layer-helper method first and the other didn't).
impl PartialEq for Scene {
    fn eq(&self, other: &Self) -> bool {
        self.viewport == other.viewport
            && self.primitives == other.primitives
            && self.animations == other.animations
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct GuiTriangle {
    /// The position a renderer actually rasterizes — screen/scene pixel
    /// space, with any active [`ActiveTransform`] already baked in. Equal
    /// to `local_points` for every pre-#267 triangle and every triangle
    /// either real GPU dispatcher (`render::mod.rs::Renderer::render`/
    /// `render::embedded::EmbeddedRenderer::render_into`) produces, since
    /// their own active transform is applied later, externally, by
    /// `render::gui_vertices`'s own `transform` parameter — this field and
    /// `local_points` only diverge for a triangle the ADR-0006 escape
    /// hatch (`tessellate_scene`/`tessellate_scene_with_text`/
    /// `tessellate_primitives`, or `tessellate_primitives_with_scale`
    /// directly) tessellated from a scene with an active
    /// `Primitive::PushTransform` scope (#267 review follow-up): that
    /// path's own internal transform stack bakes the transform in here
    /// directly, so a host reading `points` with no further transform
    /// step sees exactly what the real GPU dispatchers would draw for the
    /// same scene.
    pub points: [Point; 3],
    /// This triangle's pre-transform coordinates — the same frame `aa`'s
    /// `rect`/`radii` (when present) are in, and the frame `gui_vertices`
    /// derives the SDF's `local_pos` from. Exact under rotation: baking
    /// `points` above never touches this field, so a rotated rounded
    /// corner's SDF test always compares against its own true local
    /// coordinates, never a rotated approximation of them.
    pub local_points: [Point; 3],
    pub color: Color,
    /// Analytic coverage-based anti-aliasing this triangle's fragments are
    /// tested against (#496) — `None` for every triangle that isn't a
    /// rounded-rect `Quad` fill/stroke edge (text glyphs, icons, shadows,
    /// straight/zero-radius quad edges), which already render crisp
    /// axis-aligned edges with no curve to alias.
    pub aa: QuadAA,
    /// This triangle's own opacity multiplier, `1.0` unless the ADR-0006
    /// escape hatch tessellated it inside an active transform scope with
    /// `opacity < 1.0` (#267 review follow-up). Deliberately carried
    /// separately from `color`/`aa`'s own `stroke_color`, never folded
    /// into either one's alpha: that would be exact for `QuadAA::None`/
    /// `Fill`, but wrong for `FillStroke`, whose fill-over-stroke
    /// compositing is non-linear in its two input alphas (see
    /// `ui_triangles.wgsl`'s own `VertexInput::opacity` doc for the exact
    /// repro this would reintroduce — the same Round 6 rule `render::
    /// gui_vertices`'s own `opacity` parameter already follows for the
    /// real GPU dispatchers' case).
    pub opacity: f32,
}

impl GuiTriangle {
    /// A plain flat-color triangle with no SDF coverage test and no active
    /// transform — the common case every call site outside
    /// `tessellation::push_rounded_rect_fill`/
    /// `push_rounded_rect_fill_and_stroke`/`tessellate_primitives_with_scale`
    /// itself wants.
    pub fn solid(points: [Point; 3], color: Color) -> Self {
        Self {
            points,
            local_points: points,
            color,
            aa: QuadAA::None,
            opacity: 1.0,
        }
    }
}

/// Analytic coverage-based anti-aliasing parameters for a [`GuiTriangle`]
/// belonging to a rounded-rect [`Quad`]'s fill or stroke geometry (#496) —
/// mirrors the SDF convention `render::image`'s `rounded_box_sdf` already
/// established for `Primitive::Image`, generalized to independent per-corner
/// radii ([`CornerRadii`]) since real `Quad`/`Shadow`/`Backdrop` callers
/// (`components::shadow`, `render::backdrop`) actually use them, unlike
/// `Image`'s single `corner_radius`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum QuadAA {
    /// No SDF test — the fragment shader always treats the triangle as
    /// fully covered.
    None,
    /// Fill mode: `rect`/`radii` are the shape's own outer boundary, tested
    /// directly (negative inside, positive outside, zero on the boundary).
    Fill { rect: Rect, radii: CornerRadii },
    /// Fill + stroke combined into a single shape/draw (#502 review round
    /// 2): a separate `Fill` draw underneath a separate `Stroke` draw would
    /// double-composite their shared outer edge — two independently
    /// alpha-blended ~50%-coverage draws of the same opaque color combine
    /// to ~75% coverage, not 50%, visibly thickening/darkening a bordered
    /// rounded corner even when fill and border share a color. So a `Quad`
    /// with both a fill and a stroke gets exactly one draw, one outer-edge
    /// coverage test, and this variant to pick fill vs. stroke color by
    /// distance from that *same* outer contour. `rect`/`radii` are the
    /// quad's own outer boundary (the same contour [`QuadAA::Fill`] would
    /// use); `stroke_color`/`stroke_width` describe the border band — the
    /// fill color still travels separately as [`GuiTriangle::color`], same
    /// as every other variant. `stroke_width` is pre-clamped to half the
    /// rect's shorter side, mirroring the old geometric ring's own clamp.
    FillStroke {
        rect: Rect,
        radii: CornerRadii,
        stroke_color: Color,
        stroke_width: f32,
    },
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TextStyle {
    pub font: FontFaceId,
    pub font_size_px: f32,
    pub line_height_px: f32,
    pub color: Color,
    pub align: TextAlign,
    /// #434: semantic weight this run wants rendered. The Slug lane
    /// (`slug_text::expand_text_primitive`) maps this to whichever
    /// `FontId` the renderer currently has registered for that weight —
    /// `Bold`/`Medium` each fall back to `Regular`'s face when their own
    /// face isn't registered, same no-op-when-absent contract
    /// `slug_font_id` itself already has. The bitmap lane
    /// (`tessellation::tessellate_text`) ignores this; the built-in bitmap
    /// glyph table has one weight.
    pub weight: FontWeight,
}

/// Semantic text weight a [`TextStyle`] asks the renderer to draw with —
/// see that field's doc comment. Three variants (#434's scope: match
/// `mikui-runtime`'s `font-semibold`/`font-bold` classes plus the themed
/// `Button` label's unconditional `font-medium`, not a full variable-font
/// weight axis). `Medium` is reached only via `WgpuTheme::button_style`'s
/// own hardcoded label style — there is no `font-medium` class-parsing in
/// `mikui_runtime::style` yet (a follow-up for any caller that wants
/// medium weight on a generic `Text` node, or on other themed widgets).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum FontWeight {
    #[default]
    Regular,
    Medium,
    Bold,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TextAlign {
    Start,
    Center,
    End,
}

#[derive(Debug, Clone, PartialEq)]
pub struct TextBuffer {
    pub font: FontFaceId,
    pub size: Size,
    pub text: String,
    pub style: TextStyle,
}

#[derive(Debug, Clone, PartialEq)]
pub struct GlyphPlacement {
    pub key: GlyphKey,
    pub atlas_rect: AtlasRect,
    pub screen_rect: Rect,
    pub color: Color,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AtlasRect {
    pub x: u16,
    pub y: u16,
    pub width: u16,
    pub height: u16,
}

#[derive(Debug, Clone, PartialEq)]
pub struct RasterizedGlyph {
    pub key: GlyphKey,
    pub width: u16,
    pub height: u16,
    pub bearing_x: i16,
    pub bearing_y: i16,
    pub advance_px: f32,
    pub alpha_mask: Vec<u8>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct IconMask {
    pub icon: IconId,
    pub width: u16,
    pub height: u16,
    pub alpha_mask: Vec<u8>,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Constraints {
    pub min: Size,
    pub max: Size,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Axis {
    Horizontal,
    Vertical,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct StackStyle {
    pub axis: Axis,
    pub gap: f32,
    pub padding: Insets,
}

/// A clickable region with an associated target identifier. Overlay panels
/// push these during layout and apps hit-test them on pointer events. The
/// target type is left generic so each panel can use its own enum (tool id,
/// element key, inspector field, …) without coupling to this crate.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct HitRegion<T> {
    pub rect: Rect,
    pub target: T,
}

/// Layout snapshot for an overlay panel: the outer chrome rect plus a list of
/// interactive regions. Clicks that land inside `panel_rect` but outside every
/// entry in `hit_regions` should still be swallowed so the panel doesn't let
/// tool actions fire through its empty space.
#[derive(Debug, Clone, PartialEq)]
pub struct PanelLayout<T> {
    pub panel_rect: Option<Rect>,
    pub hit_regions: Vec<HitRegion<T>>,
}

impl<T> Default for PanelLayout<T> {
    fn default() -> Self {
        Self {
            panel_rect: None,
            hit_regions: Vec::new(),
        }
    }
}

impl<T> PanelLayout<T> {
    /// Finds the topmost region containing `point`. Later regions win, so
    /// small widgets drawn over a larger background (steppers over a slider
    /// track) are picked in preference to the backdrop.
    pub fn hit(&self, point: Point) -> Option<&HitRegion<T>> {
        self.hit_regions
            .iter()
            .rev()
            .find(|region| rect_contains(region.rect, point))
    }

    /// True when `point` lands inside the panel chrome, even if no widget
    /// region matched. Use this from apps to consume clicks on the panel's
    /// empty space instead of letting them fall through to the viewport.
    pub fn contains_panel(&self, point: Point) -> bool {
        self.panel_rect
            .map(|rect| rect_contains(rect, point))
            .unwrap_or(false)
    }
}

/// Point-in-rect test, treating the rect as half-open on the top / left and
/// closed on the bottom / right. Exposed so panels that keep their own layout
/// type (without the full `PanelLayout<T>` wrapper) share the same contract.
pub fn rect_contains(rect: Rect, point: Point) -> bool {
    point.x >= rect.origin.x
        && point.x <= rect.origin.x + rect.size.width
        && point.y >= rect.origin.y
        && point.y <= rect.origin.y + rect.size.height
}

/// Point-in-rounded-rect test (#176: exact hit-testing for embedding hosts).
///
/// `rect_contains` treats every quad as a plain rectangle, so a click in a
/// corner that `tessellation::clamp_corner_radii` + `push_rounded_rect_fill`
/// chamfer away from the rendered silhouette would still register as a hit —
/// visually missing the control but logically landing on it. This test
/// clips each corner the same way the renderer does (radius clamped to half
/// the shorter side, exactly `tessellation::clamp_corner_radii`'s formula)
/// and rejects a point that falls in the clipped-off triangle outside the
/// corner's quarter-circle.
///
/// Zero radii (the common case: most controls aren't rounded) degrade to a
/// plain bounding-box test — every point that passes `rect_contains` is
/// trivially outside all four (zero-radius) corner-exclusion zones.
pub fn rect_contains_rounded(rect: Rect, corner_radii: CornerRadii, point: Point) -> bool {
    if !rect_contains(rect, point) {
        return false;
    }

    let max_r = (rect.size.width.max(0.0).min(rect.size.height.max(0.0)) * 0.5).max(0.0);
    let top_left = corner_radii.top_left.clamp(0.0, max_r);
    let top_right = corner_radii.top_right.clamp(0.0, max_r);
    let bottom_right = corner_radii.bottom_right.clamp(0.0, max_r);
    let bottom_left = corner_radii.bottom_left.clamp(0.0, max_r);

    let left = rect.origin.x;
    let top = rect.origin.y;
    let right = rect.origin.x + rect.size.width;
    let bottom = rect.origin.y + rect.size.height;

    if top_left > 0.0 && point.x < left + top_left && point.y < top + top_left {
        return within_corner_circle(point, Point::new(left + top_left, top + top_left), top_left);
    }
    if top_right > 0.0 && point.x > right - top_right && point.y < top + top_right {
        return within_corner_circle(
            point,
            Point::new(right - top_right, top + top_right),
            top_right,
        );
    }
    if bottom_right > 0.0 && point.x > right - bottom_right && point.y > bottom - bottom_right {
        return within_corner_circle(
            point,
            Point::new(right - bottom_right, bottom - bottom_right),
            bottom_right,
        );
    }
    if bottom_left > 0.0 && point.x < left + bottom_left && point.y > bottom - bottom_left {
        return within_corner_circle(
            point,
            Point::new(left + bottom_left, bottom - bottom_left),
            bottom_left,
        );
    }
    true
}

fn within_corner_circle(point: Point, center: Point, radius: f32) -> bool {
    let dx = point.x - center.x;
    let dy = point.y - center.y;
    dx * dx + dy * dy <= radius * radius
}

/// `(css_width, css_height)` converted to physical pixels at
/// `device_pixel_ratio`, scaled down **uniformly** (never one axis alone)
/// when either would otherwise exceed `max_dim` — a device's
/// `wgpu::Limits::max_texture_dimension_2d`. A host-owned-GPU canvas
/// (`mikui_web::canvas::CanvasApp`, embedding other than hosts) can
/// otherwise request a `Surface::configure` past what the device
/// actually supports — e.g. a realistic 300-text-row page comfortably
/// exceeding the common `8192` physical-px limit at
/// `devicePixelRatio: 2` — which `configure` rejects outright rather than
/// clamping itself.
///
/// Clamping must be uniform, not per-axis, because every downstream
/// CSS/logical-to-physical conversion (the clip scissor's own per-axis
/// scaling in `render::scissor_box_from_edges`, tessellation's
/// device-pixel snap, the Slug/backdrop adapters) recovers a *single*
/// `device_pixel_ratio` scalar at render time from
/// `physical_dimension / scene.viewport.dimension` — see
/// `render::embedded::render_into` and `render::Renderer::render`, both of
/// which derive it from the *width* axis alone and reuse that one number
/// for height too. If only the height axis were clamped here (the
/// original, buggy shape of this function; #374 review follow-up round 2),
/// that recovered ratio would be correct for x and wrong for y, so a
/// `ScrollArea`'s content and its own scissor rect would land at different
/// physical y-coordinates — content silently misclipped or invisible past
/// the point where the axes diverged. Scaling both axes by the same factor
/// keeps `physical_width / css_width == physical_height / css_height`
/// always, so that single recovered scalar stays valid for every axis.
/// The visible cost is a uniformly lower-resolution backing store once
/// content is tall enough to need this at all — never skew.
///
/// Pure (no `wgpu::Device`/DOM type to construct) so it can be
/// unit-tested directly and shared across every call site that converts a
/// layout box into a physical surface size.
pub fn clamped_physical_size(
    css_width: f64,
    css_height: f64,
    device_pixel_ratio: f64,
    max_dim: u32,
) -> (u32, u32) {
    let raw_width = (css_width * device_pixel_ratio).max(1.0);
    let raw_height = (css_height * device_pixel_ratio).max(1.0);
    // >= 1.0: never upscales, only ever shrinks both axes together to
    // bring whichever is larger down to `max_dim`.
    let overflow = (raw_width.max(raw_height) / max_dim as f64).max(1.0);
    let physical_width = (raw_width / overflow).round().max(1.0) as u32;
    let physical_height = (raw_height / overflow).round().max(1.0) as u32;
    // Belt-and-suspenders against rounding pushing a dimension 1px past
    // `max_dim` (e.g. `max_dim` itself rounding up from `8191.6`).
    (physical_width.min(max_dim), physical_height.min(max_dim))
}

/// The tallest CSS height a content-driven height-growth write (e.g.
/// `mikui_web::canvas::CanvasApp::rebuild_and_render`, grown to a
/// [`crate::natural_content_height`] measurement) may ever target, given
/// `max_dim` and the current `device_pixel_ratio` — the same
/// `css * device_pixel_ratio = physical` relationship
/// [`clamped_physical_size`] converts forward, inverted.
fn max_growable_css_height(device_pixel_ratio: f64, max_dim: u32) -> f32 {
    max_dim as f32 / device_pixel_ratio.max(0.0001) as f32
}

/// Whether a content-driven height-growth write should happen, and to
/// what: `None` if `natural_height` (a [`crate::natural_content_height`]
/// measurement) already fits within `current_height` (no write needed —
/// this growth is grow-only, never shrinks an already-adequate box), or
/// a capped `Some(target)` otherwise. The cap is `max_dim` converted back
/// to CSS px at `device_pixel_ratio` ([`clamped_physical_size`]'s own
/// `max_dim` parameter, typically a device's `wgpu::Limits::
/// max_texture_dimension_2d`): past it, content is clipped — never
/// drawn, but never an invalid `Surface::configure` either — rather than
/// reachable by growing the canvas further; real pagination/viewport
/// culling is the eventual fix once content regularly gets this long.
pub fn growth_target(
    natural_height: f32,
    current_height: f32,
    device_pixel_ratio: f64,
    max_dim: u32,
) -> Option<f32> {
    let target = natural_height.min(max_growable_css_height(device_pixel_ratio, max_dim));
    (target > current_height + 0.5).then_some(target)
}

/// sRGB → linear transfer (the sRGB EOTF). Maps a gamma-encoded perceptual
/// channel in `[0, 1]` to its linear-light value so alpha blending composites
/// in the physically-correct space. `0.0`/`1.0` are fixed points; `0.5` → ~0.214.
/// Inverse of [`linear_to_srgb`]. Shared by [`Color::to_linear_rgba`] and the
/// renderer's clear/vertex boundary; the present shader carries the same math
/// in WGSL for the encode direction.
pub fn srgb_to_linear(component: f32) -> f32 {
    let component = component.clamp(0.0, 1.0);
    if component <= 0.04045 {
        component / 12.92
    } else {
        ((component + 0.055) / 1.055).powf(2.4)
    }
}

/// linear → sRGB transfer (the sRGB OETF). Inverse of [`srgb_to_linear`]. The
/// windowed present pass performs this encode on the GPU (see `present.wgsl`);
/// this CPU copy backs the round-trip unit tests and any headless encode.
pub fn linear_to_srgb(component: f32) -> f32 {
    let component = component.clamp(0.0, 1.0);
    if component <= 0.0031308 {
        component * 12.92
    } else {
        1.055 * component.powf(1.0 / 2.4) - 0.055
    }
}

/// Solves for the **linear** alpha this renderer's linear-space blend must
/// use so the final pixel (after [`Color::to_linear_rgba`]'s conversion and
/// the present pass's linear→sRGB re-encode) matches the literal sRGB-space
/// alpha blend of `fg` over `bg` at `css_alpha` — the composite a browser (or
/// any other gamma-space compositor, e.g. CSS's `color-mix`) would produce.
///
/// mikui deliberately blends in linear light (this module's own
/// color-space contract above — it fixes darkened anti-aliased text edges),
/// which is the physically correct choice, but it means the *same* nominal
/// alpha reads visibly brighter against a dark background than a gamma-space
/// reference renders (#433 review: a `rgba(255,255,255,0.045)` fill over a
/// `rgb(22,22,22)` surface composited to `rgb(64,64,64)` through this
/// renderer vs. `rgb(32,32,32)` in a browser). For a translucent tint that's
/// meant to visually *match* a gamma-space reference — not to be physically
/// correct in its own right — this computes the linear alpha that reproduces
/// the same final sRGB pixel through this renderer's actual pipeline, given
/// the specific `bg` the tint is expected to sit on. It's a per-background
/// approximation (only the alpha changes with `bg`, never the renderer's
/// blend space), not a general fix for every other translucent token's own
/// share of the same divergence — see #439.
///
/// Solved per-channel and averaged; exact when `fg` and `bg` are both
/// neutral grays (the only case this is used for today).
pub fn linear_alpha_for_srgb_blend(fg: Color, bg: Color, css_alpha: f32) -> f32 {
    let solve_channel = |fg_c: f32, bg_c: f32| -> f32 {
        let target_srgb = fg_c * css_alpha + bg_c * (1.0 - css_alpha);
        let target_linear = srgb_to_linear(target_srgb);
        let fg_linear = srgb_to_linear(fg_c);
        let bg_linear = srgb_to_linear(bg_c);
        let denom = fg_linear - bg_linear;
        if denom.abs() < f32::EPSILON {
            css_alpha
        } else {
            ((target_linear - bg_linear) / denom).clamp(0.0, 1.0)
        }
    };
    (solve_channel(fg.r, bg.r) + solve_channel(fg.g, bg.g) + solve_channel(fg.b, bg.b)) / 3.0
}

impl Point {
    pub const fn new(x: f32, y: f32) -> Self {
        Self { x, y }
    }
}

impl Size {
    pub const fn new(width: f32, height: f32) -> Self {
        Self { width, height }
    }
}

impl Rect {
    pub const fn new(origin: Point, size: Size) -> Self {
        Self { origin, size }
    }

    /// The rect's own center point — the pivot every backend's `#267`
    /// per-node rotation/scale anchors to (there is no separate pivot
    /// field on [`mikui_runtime::Transform`]; every renderer uses this).
    pub fn center(self) -> Point {
        Point::new(
            self.origin.x + self.size.width * 0.5,
            self.origin.y + self.size.height * 0.5,
        )
    }

    pub fn expand(self, amount: f32) -> Self {
        Self {
            origin: Point::new(self.origin.x - amount, self.origin.y - amount),
            size: Size::new(
                (self.size.width + amount * 2.0).max(0.0),
                (self.size.height + amount * 2.0).max(0.0),
            ),
        }
    }

    /// Expand to at least `min` on each axis, independently per axis, about
    /// the same center — unlike [`Self::expand`], which grows both axes by
    /// the same amount. A dimension that already meets `min` is left
    /// untouched. Used by widgets (e.g. `button`'s hit-target) whose
    /// *visual* rect may be smaller than a platform's minimum hit-target
    /// size on one or both axes.
    pub fn expand_to_min_size(self, min: Size) -> Self {
        let extra_w = (min.width - self.size.width).max(0.0);
        let extra_h = (min.height - self.size.height).max(0.0);
        Self {
            origin: Point::new(self.origin.x - extra_w * 0.5, self.origin.y - extra_h * 0.5),
            size: Size::new(self.size.width + extra_w, self.size.height + extra_h),
        }
    }

    pub fn inset(self, insets: Insets) -> Self {
        Self {
            origin: Point::new(self.origin.x + insets.left, self.origin.y + insets.top),
            size: Size::new(
                (self.size.width - insets.left - insets.right).max(0.0),
                (self.size.height - insets.top - insets.bottom).max(0.0),
            ),
        }
    }

    pub fn height_end(self) -> f32 {
        self.origin.y + self.size.height
    }

    pub fn width_end(self) -> f32 {
        self.origin.x + self.size.width
    }

    /// The overlap of `self` and `other`, size clamped to non-negative —
    /// a disjoint pair returns a zero-area rect at the near corner rather
    /// than a negative-size one, so callers never special-case "no
    /// overlap" apart from "a real sliver". Used to narrow a nested clip
    /// scope against its parent's (#336): a scope can only ever shrink,
    /// never grow past an ancestor's own bound.
    pub fn intersect(self, other: Rect) -> Rect {
        let x0 = self.origin.x.max(other.origin.x);
        let y0 = self.origin.y.max(other.origin.y);
        let x1 = self.width_end().min(other.width_end());
        let y1 = self.height_end().min(other.height_end());
        Rect::new(
            Point::new(x0, y0),
            Size::new((x1 - x0).max(0.0), (y1 - y0).max(0.0)),
        )
    }
}

impl Insets {
    pub const fn all(value: f32) -> Self {
        Self {
            left: value,
            top: value,
            right: value,
            bottom: value,
        }
    }

    pub const fn symmetric(horizontal: f32, vertical: f32) -> Self {
        Self {
            left: horizontal,
            top: vertical,
            right: horizontal,
            bottom: vertical,
        }
    }
}

impl CornerRadii {
    pub const fn all(radius: f32) -> Self {
        Self {
            top_left: radius,
            top_right: radius,
            bottom_right: radius,
            bottom_left: radius,
        }
    }
}

impl Color {
    /// Fully transparent — "no paint". A sentinel distinct from any named
    /// theme token: it represents the absence of a themed value, not a
    /// palette choice, so resolvers may use it without pulling a
    /// `ThemeTokens` field (see issue #205).
    pub const TRANSPARENT: Color = Color::rgba(0.0, 0.0, 0.0, 0.0);

    pub const fn rgba(r: f32, g: f32, b: f32, a: f32) -> Self {
        Self { r, g, b, a }
    }

    pub const fn rgb(r: f32, g: f32, b: f32) -> Self {
        Self { r, g, b, a: 1.0 }
    }

    /// Construct an opaque color from **sRGB perceptual** channels.
    ///
    /// Semantically identical to [`rgb`](Self::rgb) — `Color` is defined in
    /// sRGB space — but the explicit spelling documents intent at call sites
    /// that pass raw literals, per ADR 0006 §"Color space + blending". The
    /// perceptual → linear conversion happens once at the render boundary
    /// ([`to_linear_rgba`](Self::to_linear_rgba)); do not pre-linearize here.
    pub const fn from_srgb(r: f32, g: f32, b: f32) -> Self {
        Self { r, g, b, a: 1.0 }
    }

    /// [`from_srgb`](Self::from_srgb) with an explicit linear alpha coverage.
    pub const fn from_srgb_a(r: f32, g: f32, b: f32, a: f32) -> Self {
        Self { r, g, b, a }
    }

    /// Convert this sRGB-perceptual color to the **linear** RGBA the render
    /// pass composites with. The RGB channels pass through the sRGB EOTF
    /// ([`srgb_to_linear`]); alpha is a linear coverage weight and is copied
    /// through unchanged. This is the single color-space boundary conversion —
    /// see the type-level contract.
    pub fn to_linear_rgba(self) -> [f32; 4] {
        [
            srgb_to_linear(self.r),
            srgb_to_linear(self.g),
            srgb_to_linear(self.b),
            self.a,
        ]
    }

    pub const fn with_alpha(self, a: f32) -> Self {
        Self { a, ..self }
    }

    pub const fn multiply_alpha(self, factor: f32) -> Self {
        Self {
            a: self.a * factor,
            ..self
        }
    }

    /// Linearly interpolates from `self` (`t = 0.0`) to `other` (`t = 1.0`),
    /// per **sRGB-perceptual** channel (#457) — the same space every
    /// `Color` literal in the tree is authored in (see this type's own
    /// color-space contract above); [`to_linear_rgba`](Self::to_linear_rgba)
    /// still converts the *result* to linear once, at the render boundary,
    /// exactly as it would any other `Color` value. Backs the text-field
    /// focus-ring color fade (`mikui_runtime::animation::focus_ring_fade`)
    /// — the mix factor a caller passes as `t` is that fade's own `advance`
    /// delta, expected in `[0, 1]`, but not clamped here: an out-of-range
    /// `t` just extrapolates, matching every other unclamped `f32` input
    /// this crate's geometry/color types accept.
    pub fn lerp(self, other: Color, t: f32) -> Color {
        Self {
            r: self.r + (other.r - self.r) * t,
            g: self.g + (other.g - self.g) * t,
            b: self.b + (other.b - self.b) * t,
            a: self.a + (other.a - self.a) * t,
        }
    }
}

impl Scene {
    pub fn new(viewport: Size) -> Self {
        Self {
            viewport,
            primitives: Vec::new(),
            animations: Vec::new(),
            in_layer: false,
            in_layer_scanned_len: 0,
        }
    }

    pub fn push(&mut self, primitive: Primitive) {
        if matches!(
            primitive,
            Primitive::Backdrop(_) | Primitive::BackdropWithShadow { .. }
        ) {
            assert!(
                !self.in_layer() || !self.in_layer_rescan(),
                "Scene::backdrop cannot be called inside an active Scene::push_layer span"
            );
        }
        self.primitives.push(primitive);
    }

    /// Whether a [`Scene::push_layer`] span is currently open, derived
    /// from `self.primitives` itself — never a flag that only
    /// `push_layer`/`pop_layer` themselves keep in sync (#558 vibrancy
    /// review round 14, Finding 1: a flag like that can desync from the
    /// real stream, e.g. a caller that pairs `Scene::push_layer` with a
    /// raw `Scene::push(Primitive::PopLayer)` instead of the matching
    /// [`Scene::pop_layer`], or mutates the public `primitives` field
    /// directly).
    ///
    /// Round 14's own first fix re-scanned `primitives` backward from the
    /// end on every call to stay correct under both of those bypasses —
    /// correct, but **O(n) every single call**, since a scene with no
    /// layer markers at all (the overwhelming common case: most scenes
    /// never use `push_layer`) has nothing to stop the backward scan
    /// short of the very start. `N` consecutive [`Scene::backdrop`] calls
    /// on such a scene then cost `O(n)` each, `O(n²)` total (#558
    /// vibrancy review round 15, Finding 3) — a real regression on the
    /// ordinary opaque-rendering path this whole mechanism is supposed to
    /// stay out of the way of.
    ///
    /// This version instead caches the answer plus how much of
    /// `primitives` it had already scanned to reach it
    /// (`in_layer`/`in_layer_scanned_len`), and on each call only scans
    /// the **new** suffix since the last check — `primitives.push`
    /// (whether called through [`Scene::push`] or, bypassing it, directly
    /// on the public field) only ever *appends*, so that suffix is
    /// exactly the primitives neither this nor any earlier call has seen
    /// yet, and every primitive gets scanned at most once over the
    /// scene's whole lifetime: `O(1)` amortized per call, `O(n)` total
    /// across any sequence of calls, closing round 14's two bypasses
    /// (mixing `push_layer` with a raw `push(PopLayer)`, and a direct
    /// `primitives.push(PopLayer)`) exactly as before.
    ///
    /// A mutation that *shrinks* `primitives` (`truncate`/`remove`/
    /// `drain`/…) is detected here and resets the cache to a full
    /// rescan from the start — but that shrink check alone is **not**
    /// a complete answer for every direct mutation: a `primitives.
    /// clear()` followed by a refill back up to the same length (or
    /// longer) never shrinks below the old `in_layer_scanned_len`, so
    /// this method alone can still return a stale answer on its own
    /// (#558 vibrancy review round 15, advisor-caught follow-up to
    /// Finding 3). [`Scene::in_layer_rescan`] exists specifically to
    /// recover from that at the three call sites below, which is where
    /// the actual guarantee this cache provides lives — see that
    /// function's own doc. Reachable only by bypassing every `Scene`
    /// method and mutating the public `primitives` field directly
    /// (confirmed: no production call site in this workspace does
    /// this; see `in_layer_rescan`'s doc) — the same residual gap
    /// `PushClip`/`PushTransform` already have no protection against
    /// either.
    fn in_layer(&mut self) -> bool {
        if self.primitives.len() < self.in_layer_scanned_len {
            self.in_layer_scanned_len = 0;
            self.in_layer = false;
        }
        for primitive in &self.primitives[self.in_layer_scanned_len..] {
            match primitive {
                Primitive::PushLayer(_) => self.in_layer = true,
                Primitive::PopLayer => self.in_layer = false,
                _ => {}
            }
        }
        self.in_layer_scanned_len = self.primitives.len();
        self.in_layer
    }

    /// Forces a full rescan of `primitives` from the start, bypassing
    /// [`Scene::in_layer`]'s own suffix cache entirely (#558 vibrancy
    /// review round 15, advisor-caught follow-up to Finding 3): that
    /// cache's own shrink check only catches a `primitives` that is
    /// *smaller* than `in_layer_scanned_len` was the last time it was
    /// read. A direct `primitives.clear()` followed by a refill back up
    /// to the same length (or longer) never trips it — `len() <
    /// scanned_len` is false either way — so the suffix scan resumes
    /// from the middle of content that no longer has anything to do
    /// with the stale cached answer, which can then silently stay
    /// wrong (a `true` surviving a clear that removed the only
    /// `PushLayer` it came from, say) instead of being invalidated.
    ///
    /// Only called from the three `assert!` sites below, and only on
    /// the branch where the cheap [`Scene::in_layer`] answer would
    /// otherwise *panic* (`assert!(!self.in_layer() || !self.
    /// in_layer_rescan(), ...)` and its mirror) — so a stale cache can
    /// only ever cost a full rescan on a call that was already about to
    /// pay for one via the panic path, never on the ordinary,
    /// non-panicking common case `in_layer`'s own `O(1)` amortized cost
    /// is protecting. This guarantees the cache can never cause a
    /// *spurious panic* — a valid call rejected only because the cache
    /// happened to be stale — but it is **not** a complete fix for a
    /// direct bypass of `primitives`: if the stale cheap answer already
    /// *agrees* with what the caller's `assert!` wants (even though the
    /// real, rescanned answer would disagree), the `||` short-circuits
    /// before this function is ever called, so a stale cache can still
    /// let a call through that a full rescan would have rejected. That
    /// residual gap needs a direct `primitives` mutation to reach at
    /// all (confirmed by grep: no production call site in this
    /// workspace does one) — the same bypass-only reachability
    /// `PushClip`/`PushTransform` already have no protection against
    /// either, just one layer further down the same stack.
    fn in_layer_rescan(&mut self) -> bool {
        self.in_layer_scanned_len = 0;
        self.in_layer = false;
        self.in_layer()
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

    /// Open an offscreen-layer-compositing scope (#558 vibrancy review
    /// round 8): see [`Primitive::PushLayer`]/[`DisabledLayerMarker`].
    /// `opacity` is the CSS group-opacity factor this layer's children
    /// are dimmed by.
    ///
    /// # Panics
    ///
    /// If a layer span is already open (nested `push_layer` calls aren't
    /// supported — see [`DisabledLayerMarker`]'s own doc, #558 vibrancy
    /// review round 10, Finding 2). Close the active one with
    /// [`Scene::pop_layer`] first.
    pub fn push_layer(&mut self, rect: Rect, opacity: f32) {
        assert!(
            !self.in_layer() || !self.in_layer_rescan(),
            "Scene::push_layer cannot nest — close the active layer with \
             Scene::pop_layer before opening another one (#558 vibrancy \
             review round 10, Finding 2: the renderer finds a layer's \
             matching PopLayer by scanning forward for the next one and \
             has no support for a nested span inside it)"
        );
        self.push(Primitive::PushLayer(DisabledLayerMarker { rect, opacity }));
    }

    /// Close the most recently opened [`Scene::push_layer`] scope.
    ///
    /// # Panics
    ///
    /// If no layer span is currently open.
    pub fn pop_layer(&mut self) {
        assert!(
            self.in_layer() || self.in_layer_rescan(),
            "Scene::pop_layer called with no active Scene::push_layer scope to close"
        );
        self.push(Primitive::PopLayer);
    }

    pub fn shadow(&mut self, shadow: Shadow) {
        self.push(Primitive::Shadow(shadow));
    }

    pub fn quad(&mut self, quad: Quad) {
        self.push(Primitive::Quad(quad));
    }

    /// # Panics
    ///
    /// If a [`Scene::push_layer`] span is currently open — a layer's own
    /// scratch target has nothing of its own painted yet for a `Backdrop`
    /// to sample (#558 vibrancy review round 10, Finding 2). Call this
    /// before [`Scene::push_layer`] or after [`Scene::pop_layer`]
    /// instead.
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
    pub fn slug_glyph(&mut self, glyph: mikui_vector2d_wgpu::PlacedSlugGlyph) {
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

    /// Record a non-`None` animation. Atoms emit at most one instance per
    /// call; `DotAnimation::None` is a no-op so callers can pass the value
    /// straight through without an outer match.
    pub fn animate(&mut self, instance: DotAnimationInstance) {
        if matches!(instance.kind, DotAnimation::None) {
            return;
        }
        self.animations.push(instance);
    }
}

impl Constraints {
    pub const fn new(min: Size, max: Size) -> Self {
        Self { min, max }
    }
}

pub struct StackCursor {
    rect: Rect,
    style: StackStyle,
    cursor: Point,
}

impl StackCursor {
    pub fn new(rect: Rect, style: StackStyle) -> Self {
        let cursor = Point::new(
            rect.origin.x + style.padding.left,
            rect.origin.y + style.padding.top,
        );
        Self {
            rect,
            style,
            cursor,
        }
    }

    pub fn next(&mut self, size: Size) -> Rect {
        let rect = Rect::new(self.cursor, size);
        match self.style.axis {
            Axis::Horizontal => {
                self.cursor.x += size.width + self.style.gap;
            }
            Axis::Vertical => {
                self.cursor.y += size.height + self.style.gap;
            }
        }
        rect
    }

    pub fn content_bounds(&self) -> Rect {
        self.rect.inset(self.style.padding)
    }
}

pub trait Element {
    fn layout(&mut self, constraints: Constraints) -> Size;
    fn paint(&mut self, scene: &mut Scene, rect: Rect);
}

impl fmt::Display for FontFaceId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "FontFaceId({})", self.0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rect_intersect_overlapping_rects_returns_the_shared_region() {
        let a = Rect::new(Point::new(0.0, 0.0), Size::new(100.0, 100.0));
        let b = Rect::new(Point::new(40.0, 60.0), Size::new(100.0, 100.0));
        let overlap = a.intersect(b);
        assert_eq!(overlap.origin, Point::new(40.0, 60.0));
        assert_eq!(overlap.size, Size::new(60.0, 40.0));
    }

    #[test]
    fn rect_intersect_disjoint_rects_returns_zero_area() {
        let a = Rect::new(Point::new(0.0, 0.0), Size::new(10.0, 10.0));
        let b = Rect::new(Point::new(100.0, 100.0), Size::new(10.0, 10.0));
        let overlap = a.intersect(b);
        assert_eq!(overlap.size, Size::new(0.0, 0.0));
    }

    #[test]
    fn clamped_physical_size_leaves_an_in_bounds_request_untouched() {
        assert_eq!(
            clamped_physical_size(1280.0, 720.0, 2.0, 8192),
            (2560, 1440)
        );
    }

    #[test]
    fn clamped_physical_size_caps_an_oversized_height_uniformly_not_just_that_axis() {
        // A realistic long page (300 text rows, ~6,000 CSS px tall) at
        // `devicePixelRatio: 2` requests a 12,000 physical-px surface —
        // past a representative `8192` `max_texture_dimension_2d` limit,
        // which `wgpu::Surface::configure` would otherwise reject
        // outright. #374 review follow-up round 2: clamping height alone
        // (leaving width at its full, unscaled 2560) would desync the
        // physical/logical ratio between axes — every downstream
        // conversion recovers one scalar from the width axis and reuses
        // it for height, so an independent height-only clamp would make
        // that scalar wrong for y. Both axes must scale down together.
        let (width, height) = clamped_physical_size(1280.0, 6000.0, 2.0, 8192);
        assert_eq!(
            height, 8192,
            "height must clamp to the device limit, not 12000"
        );
        assert_ne!(
            width, 2560,
            "width must also scale down so the physical/logical ratio \
             stays uniform across axes, not stay at its unclamped value"
        );
        // Same effective ratio on both axes (small tolerance for integer
        // rounding), not two different ones.
        let ratio_x = width as f64 / 1280.0;
        let ratio_y = height as f64 / 6000.0;
        assert!(
            (ratio_x - ratio_y).abs() < 0.01,
            "x/y physical-per-logical ratios diverged: {ratio_x} vs {ratio_y}"
        );
    }

    #[test]
    fn clamped_physical_size_clamps_both_axes_together_when_both_overflow() {
        // A width- and height-oversized request must clamp both axes, not
        // just whichever happens to be checked first.
        assert_eq!(
            clamped_physical_size(20000.0, 20000.0, 1.0, 8192),
            (8192, 8192)
        );
    }

    #[test]
    fn clamped_physical_size_keeps_a_uniform_ratio_when_only_width_overflows() {
        // Mirror of the height-overflow case above, mirrored across axes:
        // a wide-but-short request must scale height down too, not leave
        // it at its unclamped value.
        let (width, height) = clamped_physical_size(12000.0, 800.0, 2.0, 8192);
        assert_eq!(width, 8192, "width must clamp to the device limit");
        assert_ne!(
            height, 1600,
            "height must also scale down to keep the ratio uniform"
        );
        let ratio_x = width as f64 / 12000.0;
        let ratio_y = height as f64 / 800.0;
        assert!(
            (ratio_x - ratio_y).abs() < 0.01,
            "x/y physical-per-logical ratios diverged: {ratio_x} vs {ratio_y}"
        );
    }

    #[test]
    fn growth_target_declines_to_write_when_content_already_fits() {
        assert_eq!(growth_target(400.0, 500.0, 2.0, 8192), None);
    }

    #[test]
    fn growth_target_declines_a_second_write_once_already_at_target() {
        // No write-loop: once the canvas has already grown to match
        // `natural_height`, a second call with `current_height` equal to
        // that target must not ask for another (identical) write.
        assert_eq!(growth_target(900.0, 900.0, 2.0, 8192), None);
    }

    #[test]
    fn growth_target_grows_to_natural_height_when_it_fits_under_the_cap() {
        assert_eq!(growth_target(900.0, 500.0, 2.0, 8192), Some(900.0));
    }

    #[test]
    fn growth_target_caps_an_oversized_page_at_every_representative_dpr() {
        // #374 review follow-up's own repro: a realistic long page (300
        // text rows, ~6,000 CSS px tall) comfortably exceeds a
        // representative device's texture limit at every DPR a real
        // browser reports — the write this returns must round-trip
        // through `clamped_physical_size` into a valid (in-bounds)
        // physical surface height at each one, not just a convenient
        // single case.
        let natural_height = 6000.0_f32;
        let max_dim = 8192; // stand-in `wgpu::Limits::max_texture_dimension_2d`
        for device_pixel_ratio in [1.0, 1.25, 1.5, 2.0] {
            let target = growth_target(natural_height, 500.0, device_pixel_ratio, max_dim)
                .expect("this repro must exceed the 500px current height");
            assert!(
                target <= natural_height,
                "the growth target ({target}) must never exceed the \
                 measured natural height ({natural_height}) at dpr \
                 {device_pixel_ratio}"
            );
            let (_, physical_height) =
                clamped_physical_size(1280.0, target as f64, device_pixel_ratio, max_dim);
            assert!(
                physical_height <= max_dim,
                "the written height must round-trip into a valid physical \
                 surface height at dpr {device_pixel_ratio}, got {physical_height}"
            );
        }
    }

    #[test]
    fn rect_intersect_is_a_strict_narrowing_never_wider_than_either_input() {
        // #336's nested-clip-scope contract: intersecting an inner
        // ScrollArea's own box with an outer one's already-active clip must
        // never produce something bigger than either source rect.
        let outer = Rect::new(Point::new(0.0, 0.0), Size::new(200.0, 50.0));
        let inner = Rect::new(Point::new(-30.0, -30.0), Size::new(500.0, 500.0));
        let narrowed = outer.intersect(inner);
        assert!(narrowed.size.width <= outer.size.width);
        assert!(narrowed.size.height <= outer.size.height);
        assert!(narrowed.size.width <= inner.size.width);
        assert!(narrowed.size.height <= inner.size.height);
    }

    #[test]
    fn scene_push_clip_and_pop_clip_push_matching_primitives_in_order() {
        let mut scene = Scene::new(Size::new(800.0, 600.0));
        let rect = Rect::new(Point::new(0.0, 0.0), Size::new(64.0, 64.0));
        scene.push_clip(rect);
        scene.quad(Quad {
            rect,
            fill: Color::rgb(1.0, 1.0, 1.0),
            corner_radii: CornerRadii::all(0.0),
            stroke: None,
        });
        scene.pop_clip();

        assert_eq!(scene.primitives.len(), 3);
        assert!(matches!(scene.primitives[0], Primitive::PushClip(r) if r == rect));
        assert!(matches!(scene.primitives[1], Primitive::Quad(_)));
        assert!(matches!(scene.primitives[2], Primitive::PopClip));
    }

    #[test]
    fn stack_cursor_flows_vertically() {
        let mut cursor = StackCursor::new(
            Rect::new(Point::new(0.0, 0.0), Size::new(200.0, 200.0)),
            StackStyle {
                axis: Axis::Vertical,
                gap: 8.0,
                padding: Insets::all(10.0),
            },
        );
        let first = cursor.next(Size::new(100.0, 20.0));
        let second = cursor.next(Size::new(100.0, 20.0));

        assert_eq!(first.origin.y, 10.0);
        assert_eq!(second.origin.y, 38.0);
    }

    #[test]
    fn panel_layout_hit_prefers_later_region_on_overlap() {
        let mut layout = PanelLayout::<&'static str> {
            panel_rect: Some(Rect::new(Point::new(0.0, 0.0), Size::new(200.0, 200.0))),
            ..Default::default()
        };
        layout.hit_regions.push(HitRegion {
            rect: Rect::new(Point::new(10.0, 10.0), Size::new(100.0, 100.0)),
            target: "background",
        });
        layout.hit_regions.push(HitRegion {
            rect: Rect::new(Point::new(40.0, 40.0), Size::new(20.0, 20.0)),
            target: "foreground",
        });

        let hit = layout.hit(Point::new(50.0, 50.0)).expect("point inside");
        assert_eq!(hit.target, "foreground");
    }

    #[test]
    fn panel_layout_contains_panel_only_inside_rect() {
        let layout = PanelLayout::<()> {
            panel_rect: Some(Rect::new(Point::new(100.0, 50.0), Size::new(50.0, 40.0))),
            ..Default::default()
        };

        assert!(layout.contains_panel(Point::new(120.0, 70.0)));
        assert!(!layout.contains_panel(Point::new(10.0, 10.0)));
        assert!(layout.hit(Point::new(120.0, 70.0)).is_none());
    }

    #[test]
    fn panel_layout_contains_panel_is_false_without_rect() {
        let layout: PanelLayout<()> = PanelLayout::default();
        assert!(!layout.contains_panel(Point::new(0.0, 0.0)));
    }

    #[test]
    fn srgb_linear_fixed_points_and_midpoint() {
        // 0 and 1 are fixed points in both directions.
        assert!(srgb_to_linear(0.0).abs() < f32::EPSILON);
        assert!((srgb_to_linear(1.0) - 1.0).abs() < 1e-6);
        assert!(linear_to_srgb(0.0).abs() < f32::EPSILON);
        assert!((linear_to_srgb(1.0) - 1.0).abs() < 1e-6);
        // sRGB 0.5 → ~0.214 linear (the canonical mid-gray value).
        assert!((srgb_to_linear(0.5) - 0.21404114).abs() < 1e-5);
    }

    #[test]
    fn srgb_linear_round_trips() {
        for step in 0..=20 {
            let c = step as f32 / 20.0;
            let round = linear_to_srgb(srgb_to_linear(c));
            assert!((round - c).abs() < 1e-4, "round-trip failed at {c}");
        }
    }

    #[test]
    fn to_linear_rgba_linearizes_rgb_but_preserves_alpha() {
        // Alpha is a linear coverage weight and must pass through untouched,
        // while RGB is linearized. A 50%-alpha mid-gray is the discriminating
        // case: sRGB-space blending (the old bug) would have used 0.5 for the
        // color channels instead of ~0.214.
        let linear = Color::from_srgb_a(0.5, 0.5, 0.5, 0.5).to_linear_rgba();
        assert!((linear[0] - 0.21404114).abs() < 1e-5);
        assert!((linear[1] - 0.21404114).abs() < 1e-5);
        assert!((linear[2] - 0.21404114).abs() < 1e-5);
        assert_eq!(linear[3], 0.5, "alpha stays linear");
    }

    /// #433 review: the exact rendered-pixel discrepancy a fresh codex
    /// review measured — `rgba(255,255,255,0.045)` composited over a
    /// `rgb(22,22,22)` surface read as `rgb(64,64,64)` through this
    /// renderer's linear blend, vs. `rgb(32,32,32)` for the same nominal
    /// alpha composited in plain sRGB space (what shadcn/a browser
    /// renders). `linear_alpha_for_srgb_blend` must solve for an alpha
    /// that, run back through the *same* linear blend, reproduces the
    /// sRGB-composited target instead.
    #[test]
    fn linear_alpha_for_srgb_blend_matches_measured_regression() {
        let white = Color::from_srgb(1.0, 1.0, 1.0);
        let surface = Color::from_srgb(22.0 / 255.0, 22.0 / 255.0, 22.0 / 255.0);
        let css_alpha = 0.045;

        let alpha = linear_alpha_for_srgb_blend(white, surface, css_alpha);
        // The naive (uncorrected) alpha overshoots visibly once linear-blended.
        assert!(
            alpha < css_alpha,
            "corrected alpha {alpha} should be smaller than the naive css alpha {css_alpha}"
        );

        // Re-run the renderer's actual linear blend at the corrected alpha
        // and confirm the re-encoded sRGB pixel lands on the ~32/255 target,
        // not the ~64/255 the naive alpha produced.
        let fg_linear = srgb_to_linear(white.r);
        let bg_linear = srgb_to_linear(surface.r);
        let blended_linear = fg_linear * alpha + bg_linear * (1.0 - alpha);
        let blended_srgb_255 = linear_to_srgb(blended_linear) * 255.0;
        assert!(
            (blended_srgb_255 - 32.0).abs() < 2.0,
            "corrected alpha should re-encode to ~32/255, got {blended_srgb_255}"
        );

        // The naive alpha, run through the same linear blend, reproduces the
        // measured regression (~64/255) — confirms the test's own math
        // matches what the renderer actually does.
        let naive_linear = fg_linear * css_alpha + bg_linear * (1.0 - css_alpha);
        let naive_srgb_255 = linear_to_srgb(naive_linear) * 255.0;
        assert!(
            (naive_srgb_255 - 64.0).abs() < 2.0,
            "naive alpha should reproduce the measured ~64/255 regression, got {naive_srgb_255}"
        );
    }

    #[test]
    fn linear_alpha_for_srgb_blend_is_identity_at_zero_and_full_coverage() {
        let fg = Color::from_srgb(0.9, 0.2, 0.5);
        let bg = Color::from_srgb(0.1, 0.1, 0.1);
        assert!(linear_alpha_for_srgb_blend(fg, bg, 0.0).abs() < 1e-5);
        assert!((linear_alpha_for_srgb_blend(fg, bg, 1.0) - 1.0).abs() < 1e-5);
    }

    #[test]
    fn from_srgb_matches_rgb_storage() {
        // The intent-signalling constructor stores the same channels as `rgb` —
        // the conversion is deferred to the render boundary, not construction.
        assert_eq!(Color::from_srgb(0.2, 0.4, 0.6), Color::rgb(0.2, 0.4, 0.6));
        assert_eq!(
            Color::from_srgb_a(0.2, 0.4, 0.6, 0.8),
            Color::rgba(0.2, 0.4, 0.6, 0.8)
        );
    }

    // ---- #457: Color::lerp (focus-ring fade mix) ----

    #[test]
    fn color_lerp_is_identity_at_the_endpoints_and_averages_at_the_midpoint() {
        let idle = Color::from_srgb_a(0.1, 0.2, 0.3, 0.4);
        let focused = Color::from_srgb_a(0.9, 0.8, 0.7, 1.0);
        assert_eq!(idle.lerp(focused, 0.0), idle);
        assert_eq!(idle.lerp(focused, 1.0), focused);
        let mid = idle.lerp(focused, 0.5);
        let expected = Color::from_srgb_a(0.5, 0.5, 0.5, 0.7);
        assert!((mid.r - expected.r).abs() < 1e-6);
        assert!((mid.g - expected.g).abs() < 1e-6);
        assert!((mid.b - expected.b).abs() < 1e-6);
        assert!((mid.a - expected.a).abs() < 1e-6);
    }

    // ---- #176: rect_contains_rounded (exact hit-testing) ----

    #[test]
    fn rounded_hit_test_matches_plain_rect_for_zero_radii() {
        let rect = Rect::new(Point::new(0.0, 0.0), Size::new(100.0, 50.0));
        let zero = CornerRadii::all(0.0);
        for p in [
            Point::new(0.0, 0.0),
            Point::new(99.0, 1.0),
            Point::new(1.0, 49.0),
            Point::new(50.0, 25.0),
        ] {
            assert_eq!(rect_contains_rounded(rect, zero, p), rect_contains(rect, p));
        }
    }

    #[test]
    fn rounded_hit_test_rejects_the_clipped_off_corner() {
        // A 40x40 square with a 20px corner radius: (2, 2) is well inside the
        // bounding box but sits in the triangular sliver the renderer clips
        // away from the top-left quarter-circle.
        let rect = Rect::new(Point::new(0.0, 0.0), Size::new(40.0, 40.0));
        let radii = CornerRadii::all(20.0);
        assert!(
            !rect_contains_rounded(rect, radii, Point::new(2.0, 2.0)),
            "corner pixel outside the rounded silhouette must miss"
        );
        assert!(
            rect_contains(rect, Point::new(2.0, 2.0)),
            "sanity: the plain bounding box still contains it"
        );
    }

    #[test]
    fn rounded_hit_test_accepts_the_corner_arc_and_the_center() {
        let rect = Rect::new(Point::new(0.0, 0.0), Size::new(40.0, 40.0));
        let radii = CornerRadii::all(20.0);
        // Inside the top-left corner's exclusion box (x < 20, y < 20) but
        // within the quarter-circle arc itself: dx=-5, dy=-14 from the
        // circle's center (20, 20), distance² = 221 <= 400.
        assert!(rect_contains_rounded(rect, radii, Point::new(15.0, 6.0)));
        // Dead center of the square is always inside, radii or not.
        assert!(rect_contains_rounded(rect, radii, Point::new(20.0, 20.0)));
    }

    #[test]
    fn rounded_hit_test_only_clips_rounded_corners() {
        // Asymmetric radii: only the top-left corner is rounded. The
        // top-right corner pixel must still hit even though it's as close to
        // its own (zero-radius) corner as the rejected top-left pixel was.
        let rect = Rect::new(Point::new(0.0, 0.0), Size::new(40.0, 40.0));
        let radii = CornerRadii {
            top_left: 20.0,
            top_right: 0.0,
            bottom_right: 0.0,
            bottom_left: 0.0,
        };
        assert!(!rect_contains_rounded(rect, radii, Point::new(2.0, 2.0)));
        assert!(rect_contains_rounded(rect, radii, Point::new(38.0, 2.0)));
    }

    #[test]
    fn rounded_hit_test_clamps_oversized_radii_like_the_renderer() {
        // A radius far larger than half the rect's shorter side is clamped
        // before the corner test runs — mirroring
        // `tessellation::clamp_corner_radii` so hit-testing and rendering
        // never disagree about the silhouette.
        let rect = Rect::new(Point::new(0.0, 0.0), Size::new(40.0, 20.0));
        let radii = CornerRadii::all(1000.0);
        // Clamped radius is 10 (half the shorter side), circle centered at
        // (10, 10). (3, 3) is distance ~9.9 from that center — inside the
        // clamped arc.
        assert!(rect_contains_rounded(rect, radii, Point::new(3.0, 3.0)));
        // (2, 2) is distance ~11.3 from the same center — just outside the
        // clamped arc, proving the clamp (not an unclamped 1000px radius)
        // governs the test.
        assert!(!rect_contains_rounded(rect, radii, Point::new(2.0, 2.0)));
    }

    #[test]
    fn rounded_hit_test_rejects_outside_bounding_box_first() {
        let rect = Rect::new(Point::new(0.0, 0.0), Size::new(40.0, 40.0));
        let radii = CornerRadii::all(10.0);
        assert!(!rect_contains_rounded(
            rect,
            radii,
            Point::new(100.0, 100.0)
        ));
    }

    // ---- #267: Rect::center / Affine2 / ActiveTransform ----

    fn assert_point_approx(actual: Point, expected: Point) {
        assert!(
            (actual.x - expected.x).abs() < 1e-4 && (actual.y - expected.y).abs() < 1e-4,
            "expected ~{expected:?}, got {actual:?}"
        );
    }

    #[test]
    fn rect_center_is_the_midpoint() {
        let rect = Rect::new(Point::new(10.0, 20.0), Size::new(40.0, 10.0));
        assert_point_approx(rect.center(), Point::new(30.0, 25.0));
    }

    #[test]
    fn affine_identity_leaves_points_unchanged() {
        let p = Point::new(12.0, -7.0);
        assert_point_approx(Affine2::IDENTITY.apply(p), p);
    }

    #[test]
    fn affine_around_pivot_leaves_the_pivot_fixed() {
        let pivot = Point::new(50.0, 50.0);
        let affine = Affine2::around_pivot(pivot, std::f32::consts::FRAC_PI_2, 2.0);
        assert_point_approx(affine.apply(pivot), pivot);
    }

    #[test]
    fn affine_around_pivot_rotates_90_degrees_clockwise() {
        // Clockwise-positive in a y-down pixel space: a point directly
        // "above" the pivot (smaller y) rotates to directly "right" of it
        // (larger x) under +90°.
        let pivot = Point::new(0.0, 0.0);
        let affine = Affine2::around_pivot(pivot, std::f32::consts::FRAC_PI_2, 1.0);
        assert_point_approx(affine.apply(Point::new(0.0, -10.0)), Point::new(10.0, 0.0));
    }

    #[test]
    fn affine_around_pivot_scales_about_the_pivot() {
        let pivot = Point::new(10.0, 10.0);
        let affine = Affine2::around_pivot(pivot, 0.0, 2.0);
        // A point 5 units right of the pivot ends up 10 units right of it;
        // the pivot itself stays fixed (checked by the dedicated test
        // above).
        assert_point_approx(affine.apply(Point::new(15.0, 10.0)), Point::new(20.0, 10.0));
    }

    #[test]
    fn affine_compose_matches_applying_inner_then_self() {
        let pivot_a = Point::new(0.0, 0.0);
        let inner = Affine2::around_pivot(pivot_a, std::f32::consts::FRAC_PI_2, 1.0);
        let pivot_b = Point::new(5.0, 5.0);
        let outer = Affine2::around_pivot(pivot_b, 0.0, 2.0);

        let p = Point::new(3.0, -4.0);
        let composed = outer.compose(&inner).apply(p);
        let sequential = outer.apply(inner.apply(p));
        assert_point_approx(composed, sequential);
    }

    #[test]
    fn transform_rect_bounds_under_pure_scale_is_exact() {
        let pivot = Point::new(10.0, 10.0);
        let affine = Affine2::around_pivot(pivot, 0.0, 2.0);
        let rect = Rect::new(Point::new(5.0, 5.0), Size::new(10.0, 10.0));
        // A pure scale maps an axis-aligned rect to another axis-aligned
        // rect exactly — no rotation to approximate away.
        let bounds = affine.transform_rect_bounds(rect);
        assert_point_approx(bounds.origin, Point::new(0.0, 0.0));
        assert!((bounds.size.width - 20.0).abs() < 1e-4);
        assert!((bounds.size.height - 20.0).abs() < 1e-4);
    }

    #[test]
    fn transform_rect_bounds_under_rotation_contains_every_corner() {
        let pivot = Point::new(0.0, 0.0);
        let affine = Affine2::around_pivot(pivot, std::f32::consts::FRAC_PI_4, 1.0);
        let rect = Rect::new(Point::new(-5.0, -5.0), Size::new(10.0, 10.0));
        let bounds = affine.transform_rect_bounds(rect);
        let corners = [
            Point::new(rect.origin.x, rect.origin.y),
            Point::new(rect.width_end(), rect.origin.y),
            Point::new(rect.origin.x, rect.height_end()),
            Point::new(rect.width_end(), rect.height_end()),
        ];
        for corner in corners {
            let transformed = affine.apply(corner);
            assert!(
                transformed.x >= bounds.origin.x - 1e-4
                    && transformed.x <= bounds.width_end() + 1e-4
                    && transformed.y >= bounds.origin.y - 1e-4
                    && transformed.y <= bounds.height_end() + 1e-4,
                "rotated corner {transformed:?} escaped bounding box {bounds:?}"
            );
        }
    }

    #[test]
    fn active_transform_identity_compose_local_matches_around_pivot() {
        let local = NodeTransform {
            pivot: Point::new(20.0, 20.0),
            rotation: 0.3,
            scale: 1.5,
            opacity: 0.5,
        };
        let composed = ActiveTransform::IDENTITY.compose_local(local);
        assert_eq!(
            composed.affine,
            Affine2::around_pivot(local.pivot, local.rotation, local.scale)
        );
        assert_eq!(composed.opacity, 0.5);
    }

    #[test]
    fn active_transform_compose_local_multiplies_opacity() {
        let ancestor = ActiveTransform {
            affine: Affine2::IDENTITY,
            opacity: 0.5,
        };
        let local = NodeTransform {
            pivot: Point::new(0.0, 0.0),
            rotation: 0.0,
            scale: 1.0,
            opacity: 0.5,
        };
        assert_eq!(ancestor.compose_local(local).opacity, 0.25);
    }

    // #558 vibrancy review round 10, Finding 2: a nested `push_layer`
    // used to silently build a scene that panicked much later, deep in
    // the renderer's own `LaneDraw::clip` (`unreachable!`), with no
    // indication of which scene construction caused it. `Scene::
    // push_layer` must now reject the second, nested call immediately,
    // at the actual misuse site.
    #[test]
    #[should_panic(expected = "Scene::push_layer cannot nest")]
    fn push_layer_panics_on_a_nested_layer_span() {
        let mut scene = Scene::new(Size::new(100.0, 100.0));
        let rect = Rect::new(Point::new(0.0, 0.0), Size::new(10.0, 10.0));
        scene.push_layer(rect, 0.5);
        scene.push_layer(rect, 0.5);
    }

    #[test]
    fn push_layer_then_pop_layer_then_push_layer_again_does_not_panic() {
        // Two sequential (never nested) layer spans must stay legal —
        // only *nesting* is forbidden.
        let mut scene = Scene::new(Size::new(100.0, 100.0));
        let rect = Rect::new(Point::new(0.0, 0.0), Size::new(10.0, 10.0));
        scene.push_layer(rect, 0.5);
        scene.pop_layer();
        scene.push_layer(rect, 0.5);
        scene.pop_layer();
    }

    #[test]
    #[should_panic(expected = "Scene::pop_layer called with no active")]
    fn pop_layer_panics_with_no_open_layer_span() {
        let mut scene = Scene::new(Size::new(100.0, 100.0));
        scene.pop_layer();
    }

    // #558 vibrancy review round 14, Finding 1: a caller that pairs
    // `push_layer` with a raw `push(Primitive::PopLayer)` instead of
    // the matching `pop_layer` produced a *balanced primitive stream*
    // (a real PushLayer/PopLayer pair) but left the old separately
    // tracked `in_layer` flag stuck at `true` — the stream itself said
    // "closed", but the flag disagreed, so the very next `push_layer`
    // call panicked incorrectly. `Scene::in_layer` is now derived
    // directly from `self.primitives`, so there is no separate flag
    // left to desync: the mixed-API sequence below must produce the
    // exact same result as always calling `pop_layer` would.
    #[test]
    fn push_layer_then_raw_push_pop_layer_then_push_layer_again_does_not_panic() {
        let mut scene = Scene::new(Size::new(100.0, 100.0));
        let rect = Rect::new(Point::new(0.0, 0.0), Size::new(10.0, 10.0));
        scene.push_layer(rect, 0.5);
        // The exact reviewer repro: close the span via the raw `push`
        // API instead of `pop_layer`. The primitive stream this
        // produces is indistinguishable from calling `pop_layer`
        // itself — `in_layer` must treat it identically.
        scene.push(Primitive::PopLayer);
        scene.push_layer(rect, 0.5);
        scene.pop_layer();
    }

    // The public `primitives` field is just as reachable as `push` —
    // directly appending a `PushLayer`/`PopLayer` primitive (bypassing
    // every `Scene` method entirely) must be tracked identically, for
    // the same "the stream is the only state" reason.
    #[test]
    fn push_layer_then_direct_primitives_pop_layer_then_push_layer_again_does_not_panic() {
        let mut scene = Scene::new(Size::new(100.0, 100.0));
        let rect = Rect::new(Point::new(0.0, 0.0), Size::new(10.0, 10.0));
        scene.push_layer(rect, 0.5);
        scene.primitives.push(Primitive::PopLayer);
        scene.push_layer(rect, 0.5);
        scene.pop_layer();
    }

    // #558 vibrancy review round 10, Finding 2: a `Backdrop` inside a
    // single layer hit a similar unreachable-deep-in-the-renderer panic
    // — `Scene::backdrop` must now reject it immediately too.
    #[test]
    #[should_panic(expected = "Scene::backdrop cannot be called inside an active")]
    fn backdrop_panics_inside_an_open_layer_span() {
        let mut scene = Scene::new(Size::new(100.0, 100.0));
        let rect = Rect::new(Point::new(0.0, 0.0), Size::new(10.0, 10.0));
        scene.push_layer(rect, 0.5);
        scene.backdrop(Backdrop {
            rect,
            corner_radii: CornerRadii::all(0.0),
            blur_radius: 8.0,
            tint: Color::rgba(0.0, 0.0, 0.0, 0.0),
        });
    }

    #[test]
    fn backdrop_outside_any_layer_span_does_not_panic() {
        let mut scene = Scene::new(Size::new(100.0, 100.0));
        let rect = Rect::new(Point::new(0.0, 0.0), Size::new(10.0, 10.0));
        scene.backdrop(Backdrop {
            rect,
            corner_radii: CornerRadii::all(0.0),
            blur_radius: 8.0,
            tint: Color::rgba(0.0, 0.0, 0.0, 0.0),
        });
        scene.push_layer(rect, 0.5);
        scene.pop_layer();
        scene.backdrop(Backdrop {
            rect,
            corner_radii: CornerRadii::all(0.0),
            blur_radius: 8.0,
            tint: Color::rgba(0.0, 0.0, 0.0, 0.0),
        });
    }

    #[test]
    #[should_panic(expected = "Scene::backdrop cannot be called inside an active")]
    fn backdrop_with_shadow_panics_inside_an_open_layer_span() {
        let mut scene = Scene::new(Size::new(100.0, 100.0));
        let rect = Rect::new(Point::new(0.0, 0.0), Size::new(10.0, 10.0));
        let corner_radii = CornerRadii::all(2.0);
        scene.push_layer(rect, 0.5);
        scene.push(Primitive::BackdropWithShadow {
            backdrop: Backdrop {
                rect,
                corner_radii,
                blur_radius: 8.0,
                tint: Color::TRANSPARENT,
            },
            shadow: Shadow {
                rect,
                corner_radii,
                blur_radius: 4.0,
                spread: 0.0,
                color: Color::rgb(0.0, 0.0, 0.0),
                offset_x: 0.0,
                offset_y: 1.0,
            },
        });
    }

    // #558 vibrancy review round 15, Finding 3: round 14's own first fix
    // re-scanned the *entire* `primitives` vec backward on every single
    // `Scene::backdrop`/`push_layer`/`pop_layer` call — `O(n)` per call,
    // `O(n²)` total for `N` consecutive `backdrop` calls on a scene with
    // no layer markers at all (the common case, since most scenes never
    // use `push_layer`). The amortized-cache fix makes each call only
    // scan the primitives added since the *previous* call, so the total
    // cost across any sequence of calls is `O(n)`, not `O(n²)`.
    //
    // A real duration threshold, not just a correctness assertion,
    // because the defect this pins is specifically about *cost*, not
    // about any wrong value — a quadratic version of this loop still
    // returns the right answer, it just takes dramatically longer to.
    // `100_000` consecutive calls: comfortably sub-second under the
    // `O(n)` fix (each call only ever scans ~1 new primitive), but
    // `O(n²)` would mean on the order of 10 billion comparisons — many
    // minutes, not milliseconds, on any real machine. `5` seconds is a
    // wide enough margin to never flake on a loaded CI runner while
    // still being hopelessly short for the quadratic behavior this test
    // exists to catch.
    #[test]
    fn many_consecutive_backdrops_on_a_scene_with_no_layer_markers_stays_fast() {
        let mut scene = Scene::new(Size::new(100.0, 100.0));
        let rect = Rect::new(Point::new(0.0, 0.0), Size::new(10.0, 10.0));
        let start = std::time::Instant::now();
        for _ in 0..100_000 {
            scene.backdrop(Backdrop {
                rect,
                corner_radii: CornerRadii::all(0.0),
                blur_radius: 8.0,
                tint: Color::rgba(0.0, 0.0, 0.0, 0.0),
            });
        }
        let elapsed = start.elapsed();
        assert!(
            elapsed < std::time::Duration::from_secs(5),
            "100,000 consecutive Scene::backdrop calls on a scene with no \
             layer markers took {elapsed:?} — Scene::in_layer's own cache \
             must make each call O(1) amortized, not re-scan the whole \
             (ever-growing) primitive stream from scratch every time"
        );
    }

    // The same amortized cache must still give the exact right answer
    // when it's actually exercised by real layer spans interleaved with
    // plain primitives, not just stay fast on a scene that never uses
    // one at all.
    #[test]
    fn in_layer_cache_stays_correct_across_many_interleaved_layer_spans() {
        let mut scene = Scene::new(Size::new(100.0, 100.0));
        let rect = Rect::new(Point::new(0.0, 0.0), Size::new(10.0, 10.0));
        for _ in 0..1_000 {
            scene.backdrop(Backdrop {
                rect,
                corner_radii: CornerRadii::all(0.0),
                blur_radius: 8.0,
                tint: Color::rgba(0.0, 0.0, 0.0, 0.0),
            });
            scene.push_layer(rect, 0.5);
            scene.quad(Quad {
                rect,
                fill: Color::rgba(1.0, 1.0, 1.0, 1.0),
                corner_radii: CornerRadii::all(0.0),
                stroke: None,
            });
            scene.pop_layer();
        }
        // Still open to another `backdrop` immediately after the loop's
        // last `pop_layer` — proves the cache's final state tracks the
        // real stream, not just whatever it answered partway through.
        scene.backdrop(Backdrop {
            rect,
            corner_radii: CornerRadii::all(0.0),
            blur_radius: 8.0,
            tint: Color::rgba(0.0, 0.0, 0.0, 0.0),
        });
    }

    // #558 vibrancy review round 15, advisor-caught follow-up to
    // Finding 3: `Scene::in_layer`'s suffix-cache shrink check only
    // catches a `primitives` that is *smaller* than the last recorded
    // `in_layer_scanned_len` — a direct `primitives.clear()` followed
    // by a refill back up to the same (or greater) length never trips
    // it, so the stale cached `true` left over from before the clear
    // would otherwise survive and wrongly fail the `backdrop` below.
    // `Scene::in_layer_rescan` exists specifically to recover from
    // this: the exact repro `in_layer_rescan`'s own doc comment works
    // through by hand.
    #[test]
    fn push_layer_then_clear_then_refill_then_backdrop_does_not_panic() {
        let mut scene = Scene::new(Size::new(100.0, 100.0));
        let rect = Rect::new(Point::new(0.0, 0.0), Size::new(10.0, 10.0));
        scene.push_layer(rect, 0.5);
        scene.quad(Quad {
            rect,
            fill: Color::rgba(1.0, 1.0, 1.0, 1.0),
            corner_radii: CornerRadii::all(0.0),
            stroke: None,
        });
        scene.pop_layer();
        // Bypasses every `Scene` method, same as the two round-14
        // bypass tests above — this is the only way to desync the
        // cache from the real stream at all.
        scene.primitives.clear();
        scene.quad(Quad {
            rect,
            fill: Color::rgba(1.0, 1.0, 1.0, 1.0),
            corner_radii: CornerRadii::all(0.0),
            stroke: None,
        });
        scene.quad(Quad {
            rect,
            fill: Color::rgba(1.0, 1.0, 1.0, 1.0),
            corner_radii: CornerRadii::all(0.0),
            stroke: None,
        });
        scene.quad(Quad {
            rect,
            fill: Color::rgba(1.0, 1.0, 1.0, 1.0),
            corner_radii: CornerRadii::all(0.0),
            stroke: None,
        });
        // The real stream now has no `PushLayer`/`PopLayer` at all —
        // this must succeed, not panic on a stale cached `true` from
        // before the clear.
        scene.backdrop(Backdrop {
            rect,
            corner_radii: CornerRadii::all(0.0),
            blur_radius: 8.0,
            tint: Color::rgba(0.0, 0.0, 0.0, 0.0),
        });
    }

    // Same desync, reached by directly reassigning `primitives` wholesale
    // (`scene.primitives = vec![...]`) rather than clearing and refilling
    // it in place — just as reachable through the public field, and a
    // simpler way to land on a *shorter* replacement that still isn't
    // shorter than the stale `in_layer_scanned_len`, as long as a few
    // more primitives get pushed afterward before the next check.
    #[test]
    fn push_layer_then_reassign_primitives_then_backdrop_does_not_panic() {
        let mut scene = Scene::new(Size::new(100.0, 100.0));
        let rect = Rect::new(Point::new(0.0, 0.0), Size::new(10.0, 10.0));
        scene.push_layer(rect, 0.5);
        scene.quad(Quad {
            rect,
            fill: Color::rgba(1.0, 1.0, 1.0, 1.0),
            corner_radii: CornerRadii::all(0.0),
            stroke: None,
        });
        scene.pop_layer();

        scene.primitives = vec![
            Primitive::Quad(Quad {
                rect,
                fill: Color::rgba(1.0, 1.0, 1.0, 1.0),
                corner_radii: CornerRadii::all(0.0),
                stroke: None,
            }),
            Primitive::Quad(Quad {
                rect,
                fill: Color::rgba(1.0, 1.0, 1.0, 1.0),
                corner_radii: CornerRadii::all(0.0),
                stroke: None,
            }),
            Primitive::Quad(Quad {
                rect,
                fill: Color::rgba(1.0, 1.0, 1.0, 1.0),
                corner_radii: CornerRadii::all(0.0),
                stroke: None,
            }),
        ];

        scene.backdrop(Backdrop {
            rect,
            corner_radii: CornerRadii::all(0.0),
            blur_radius: 8.0,
            tint: Color::rgba(0.0, 0.0, 0.0, 0.0),
        });
    }
}
