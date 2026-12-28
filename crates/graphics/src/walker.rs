//! AppTree to Scene projection for the wgpu backend.
//! The walker consumes `mikui_runtime::AppTree`, emits `Scene` primitives, and
//! collects hit-test data for pointer routing.
//!
//! The walker is the wgpu-side equivalent of
//! `mikui_web::render::render_tree` (per ADR 0006): it consumes the
//! runtime tree directly, emits [`crate::Primitive`]s through the
//! tessellation pipeline already wired up by the v0.4.x tessellator port
//! (ADR 0004), and collects a per-frame `Vec<HitTestEntry>` for the
//! input router to reverse-paint-order hit-test against.
//!
//! ## Public entry
//!
//! ```ignore
//! pub fn walk_app_tree(
//!     tree: &mikui_runtime::AppTree,
//!     registry: &WgpuRendererRegistry,
//!     options: &WalkOptions,
//! ) -> Result<WalkOutput, MikuiError>;
//! ```
//!
//! This is the round-10 §"Concrete Shape" signature. The function
//! allocates a fresh `Scene` / hit-test vec / layouts vec per call,
//! returns them in a `WalkOutput`, and lets callers (`WgpuApp`,
//! tests, future tooling) consume the result without threading mut
//! refs through their event-loop code.
//!
//! ## Layout model (#287)
//!
//! The walker calls [`mikui_layout::compute_layout`] once per
//! [`walk_app_tree`]/[`walk_app_tree_cached`] pass, over the same
//! `mikui_runtime::AppTree` it paints, via [`WgpuLeafMeasure`] — this
//! module's [`mikui_layout::LeafMeasure`] implementation (promoted from the
//! sketch `crates/graphics/tests/mikui_layout_interop.rs` proved compatible
//! for issue #63). That single [`mikui_layout::LayoutResult`] is threaded
//! through the whole walk; `render_view`/`render_text`/`render_button` each
//! just look up their node's already-computed [`crate::types::Rect`]
//! instead of threading `cursor_y`/`content_x`/`content_width` through a
//! combined measure-and-paint pass the way v0.6.0 did.
//!
//! Layout and leaf measurement run for the **whole** tree on every call —
//! there is no per-subtree layout memoization yet (`mikui_layout::LayoutResult`
//! has no incremental/subtree-scoped entry point today; that's a
//! `mikui-layout` API gap, not a `walker.rs` one, and is deferred to a
//! follow-up rather than bundled into this surgery). [`WalkCache`] (#229)
//! still reuses cached *primitives/hit-entries/layouts* for an unchanged
//! subtree at an unchanged position — see "Per-subtree dirty tracking"
//! below — it just no longer saves the layout math itself.
//!
//! `mikui_layout::compute_layout` has no notion of the walker's old
//! `VIEWPORT_OUTER_MARGIN_PX` (a v0.6.0-only stylistic choice, not a real
//! layout concern — the canonical showcase tree gets its margins from
//! explicit `px-4`/`py-8` classes, same as real Tailwind): the root now
//! lays out flush against the full viewport, like any other backend
//! `mikui_layout` drives. A tree that wants an outer margin asks for one with
//! a class, the same way it asks for any other spacing.
//!
//! Custom nodes use the existing leaf sizing and overlay rules unless their
//! renderer opts into flex layout via [`crate::WgpuRenderable::container_insets`].
//! A renderer that returns [`WgpuRenderOutcome::RecurseChildren`] then walks
//! descendants using their precomputed layout. A renderer that paints its own
//! fill can set [`WgpuRenderCtx::current_background`] for its descendants.
//!
//! Falsifiable check: `grep -n "mikui_layout" crates/graphics/src/walker.rs`
//! returns a real call site in `walk_app_tree_inner` as of #287.
//!
//! ## Anti-patterns avoided (issue #56 + Codex round 10)
//!
//! - **No `thread_local!` for the active tree** — walker is parameterised
//!   on `&AppTree` directly, never via global state.
//! - **No `wgpu::*` / `winit::*` calls** — walker only writes into
//!   `Scene` + `Vec<HitTestEntry>`; the renderer + input modules own
//!   platform calls.
//! - **No raw `nodes[i]` indexing** — every lookup goes through
//!   `tree.get(id)` so the generation-counter staleness guard fires
//!   when a NodeId points at a recycled slot.
//!
//! ## Per-subtree dirty tracking (#229)
//!
//! [`walk_app_tree`] is the stateless reference implementation: a fresh
//! `Scene` / hit-test vec / layouts vec every call, no caching, exactly the
//! Codex round-7/round-10 "eager rebuild on the dirty signal" model this
//! module used to document unconditionally. [`walk_app_tree_cached`] is the
//! opt-in incremental sibling a long-lived host (`WgpuApp`) drives instead:
//! it threads a [`WalkCache`] through the same recursive walk, and at each
//! node [`AppTree::subtree_revision`] says whether anything under that node
//! changed since the cache entry was built. A clean built-in (`View` /
//! `Text` / `Button`) subtree is spliced from the cached primitives / hit
//! entries / layouts instead of being re-walked — no layout math, no text
//! measurement, no registry dispatch for anything underneath it.
//!
//! A subtree is cached only when the walk that built it touched no
//! `NodeKind::Custom` node anywhere inside it (tracked via
//! [`WalkStats`]'s internal `saw_custom` bookkeeping). Extension renderers
//! can read state that lives outside the tree entirely (scroll offset,
//! the pointer, the toast queue, wall-clock-driven animation) — see
//! `crate::bridge::WgpuRenderable` — so their output is not a pure function
//! of `subtree_revision` and must never be treated as cacheable.
//!
//! The cache key also requires the entry's final [`crate::types::Rect`] (as
//! [`mikui_layout::compute_layout`] computed it this call) and inherited
//! foreground color to match exactly — no translation is attempted (#287
//! redesigned this key from the pre-#287 `content_x`/`cursor_y`/
//! `content_width` triple to the node's own computed rect, now that layout
//! is a separate upfront pass rather than something threaded through the
//! same walk that builds the cache). This means a changed node still
//! invalidates every later sibling whose *rect* moved as a result (the
//! common "same text, same wrapped height" tick does not change any later
//! sibling's rect at all), but it can never reuse a stale position: a
//! near-miss just falls back to a normal re-walk of that one subtree,
//! identical to the stateless path.

use std::collections::HashMap;
use std::sync::Arc;

use mikui_core::error::MikuiError;
use mikui_layout::{LeafMeasure, Measured};
use mikui_runtime::{
    ActionId, AppTree, ButtonVariant, ColorRole, ImageFormat, ImageSource as RuntimeImageSource,
    NodeId, NodeKind, ResolvedStyle, TextVariant,
};
use mikui_style::element::Paragraph;
use mikui_text::{
    FontId, FontRegistryRevision, HintingMode, LayoutSpec, TextSystem, VariationSettings,
};

use crate::balance;
use crate::bridge::{WgpuRenderCtx, WgpuRenderOutcome, WgpuRendererRegistry};
use crate::components::{
    card, composite_over, disabled_dim, disabled_stroke_color, emit_inset_focus_ring,
    image as render_image_primitive, scroll_area, BlendSpace, ScrollAreaViewport, StrokeDrawShape,
    DISABLED_ALPHA_FACTOR, DISABLED_CSS_ALPHA_FACTOR, FOCUS_RING_HALO_ALPHA, MIN_TOUCH_TARGET_PX,
};
use crate::rich_text::{PreparedRichText, TextFaces};
use crate::scroll::ScrollState;
use crate::tessellation::{line_budget, map_align};
use crate::theme::{
    ButtonSize, ButtonStyle, ButtonVariant as ThemeButtonVariant, CardStyle, InputStyle,
    ShadowStyle, TextVariant as ThemeTextVariant, WgpuTheme,
};
use crate::types::{
    ActiveTransform, Affine2, Color, CornerRadii, FontWeight, ImageEncoding, ImageSource,
    NodeTransform, Point, Primitive, Quad, Rect, Scene, Size, Stroke, Text, TextAlign, TextStyle,
};

mod avatar;
mod button_group;
mod calendar;
mod context_surface;
mod dashed_border;
mod fixed_layers;
pub mod frames;
pub(crate) mod hover_card;
pub(crate) mod icon;
pub(crate) mod input_group;
#[cfg(native_shell)]
pub(crate) mod menubar;

// Isolated #253 diagnostic; no production cache policy is changed by the probe.
#[cfg(all(test, feature = "slug", feature = "opentype-shaping"))]
#[path = "walker/bidi_label_tests.rs"]
mod bidi_label_tests;
#[cfg(test)]
mod cache_probe;
#[cfg(test)]
mod composition_tests;
mod conversation;
#[cfg(test)]
mod copy_cache_probe;
#[cfg(test)]
mod custom_cache_probe;
#[cfg(test)]
mod hover_presentation_tests;
#[cfg(test)]
mod hover_underline_tests;
pub(crate) mod preformatted;
pub(crate) mod select_list;
pub(crate) mod selection;
mod shimmer;
pub use preformatted::{viewport as preformatted_text_viewport, TextViewport};

/// Every active `ScrollArea` ancestor's own rounded clip shape (#511
/// second review round 3). The innermost ancestor's own entry lands
/// first (its own `render_scroll_area` call's hit-filter runs and
/// appends before any enclosing one's does, since `walk_children`
/// returns depth-first), but the order is never significant: every
/// entry is tested independently as a conjunction — see
/// [`HitTestEntry::rounded_clip`]'s own doc comment.
pub type RoundedClipChain = Arc<Vec<(Rect, CornerRadii)>>;

/// One interactive region or inert blocker collected during the walk. The
/// input router hit-tests the rounded silhouette and fires `action` only for
/// enabled entries (looked up in the tree's `ActionRegistry`).
///
/// Per-frame collection is `Vec` rather than a long-lived map because
/// the walker rebuilds the list each frame (eager rebuild on dirty
/// signal — ADR 0006). Reverse iteration handles overlap (topmost-wins).
///
/// Field names match the round-10 §"Concrete Shape" sketch (`node`,
/// `rect`, `action`).
///
/// No longer `Copy` (#511 second review round 3): `rounded_clip`'s
/// `Arc<Vec<_>>` isn't. Every prior call site either already used
/// `.clone()`/`.cloned()` or needs it now — the compiler finds every
/// remaining `.copied()`/implicit-copy call site that assumed otherwise.
#[derive(Debug, Clone, PartialEq)]
pub struct HitTestEntry {
    pub node: NodeId,
    pub rect: Rect,
    pub action: Option<ActionId>,
    /// An inert painted silhouette: stops hit traversal without hover,
    /// arming, activation, or touch-target expansion. Enabled entries with
    /// no action remain interactive (for example, hover-only controls).
    pub disabled: bool,
    /// Corner radii of the rendered silhouette this entry hit-tests against
    /// (#176). Hit-testing against `rect` alone would accept clicks in the
    /// triangular slivers the renderer chamfers away from a rounded quad;
    /// carrying the same radii here lets [`crate::pointer::hit_test`] reject
    /// those pixels via [`crate::types::rect_contains_rounded`].
    pub corner_radii: CornerRadii,
    /// A `ScrollArea` ancestor's clip bound (#349 review round 3), as the
    /// plain intersection of every enclosing `ScrollArea`'s own box —
    /// `None` when nothing clips this entry. Deliberately kept separate
    /// from `rect`/`corner_radii` rather than folded into a shrunk rect:
    /// [`crate::types::rect_contains_rounded`]'s own corner-radius
    /// clamp (`max_r = min(rect.width, rect.height) * 0.5`) is defined
    /// relative to whatever rect it's handed, so clamping it against a
    /// *clip* rect — rather than the silhouette's own, real size — would
    /// distort a radius that was never affected by the clip at all (an
    /// untouched corner shrinking just because the box got mostly
    /// scrolled out of view), while zeroing a radius outright on a
    /// barely-clipped edge re-admits the real chamfered sliver that
    /// edge's corner still (mostly) excludes. `rect`/`corner_radii`
    /// always describe the entry's true, full-size painted silhouette;
    /// `clip_rect`, when present, is tested as a separate, always-hard
    /// rectangular bound a point must *also* land inside — a plain-rect
    /// fast-reject against the combined intersection, cheaper than
    /// walking `rounded_clip`'s own chain, but (#511 second review round
    /// 3) no longer the *only* test a `ScrollArea` ancestor imposes: see
    /// `rounded_clip` below for the shape-exact one. See
    /// [`crate::pointer::hit_test`] (the `pub(crate)` helper it delegates
    /// to applies this field directly).
    pub clip_rect: Option<Rect>,
    /// Every active `ScrollArea` ancestor's own rounded clip shape (#511
    /// second review round 3), or `None` when nothing clips this entry
    /// — see [`RoundedClipChain`]'s own doc for the order entries land
    /// in (not significant). `render_scroll_area` now opens a real
    /// *rounded* clip (`Scene::push_clip_rounded`), not a hard
    /// rectangular scissor, so a point just outside an ancestor's own
    /// rounded corner but still inside `clip_rect`'s plain rectangular
    /// bound (reproduced: a button scrolled upward inside a
    /// `rounded-md` `ScrollArea` still received a click at a corner
    /// pixel the render pass's own rounded mask excludes) must still
    /// miss. Kept as a *list* of every ancestor's own `(rect,
    /// corner_radii)`, not collapsed into one running intersection, for
    /// the exact reason the render-side `ClipMask` moved off a
    /// fixed-capacity single-shape design in the same round: a rounded
    /// shape doesn't compose under intersection the way a plain rect
    /// does, so each ancestor's own shape must be tested independently
    /// (a point is inside the clip region only if it is inside *every*
    /// entry's own `rect_contains_rounded`). `Arc`-shared because the
    /// walker builds one chain per distinct incoming chain, not one per
    /// hit, inside `render_scroll_area`'s own hit-filter — see that
    /// function's doc comment.
    pub rounded_clip: Option<RoundedClipChain>,
    /// The rect [`crate::pointer::dispatch_custom_click`]'s position-
    /// mapping arms (`"segmented_select"`'s `segment_index_at`,
    /// `"slider"`'s `fraction_at`) should measure a click/drag position
    /// against, when it differs from this entry's own hit-test `rect` —
    /// `None` means use `rect` itself, the common case (and the only case
    /// before #580/#598's review follow-up). A slider accepts presses
    /// across its whole box and maps positions along the inset path
    /// travelled by the thumb's center.
    pub value_rect: Option<Rect>,
    /// The composed transform (#1205) every enclosing node transform scope
    /// applied when this entry was painted, mapping the entry's layout-space
    /// `rect` onto the screen — `None` when no scope encloses it.
    /// [`crate::pointer::hit_test`] maps the cursor through its inverse
    /// before testing `rect`/`corner_radii`; a singular transform (scale
    /// zero) is never hit. `clip_rect`/`rounded_clip` are still tested
    /// against the untransformed cursor.
    pub transform: Option<crate::types::Affine2>,
}

impl HitTestEntry {
    /// Anchor floating content to the visible part of a scrolled control.
    pub(crate) fn visible_anchor(&self, viewport: Size) -> Option<Rect> {
        let viewport = Rect::new(Point::new(0.0, 0.0), viewport);
        let visible = self
            .rect
            .intersect(self.clip_rect.unwrap_or(viewport))
            .intersect(viewport);
        (visible.size.width > 0.0 && visible.size.height > 0.0).then_some(visible)
    }
}

pub(crate) fn trigger_visible(hit: &HitTestEntry, visible: Rect) -> bool {
    if visible.size.width <= 0.0 || visible.size.height <= 0.0 {
        return false;
    }
    hit.rounded_clip
        .as_ref()
        .is_none_or(|clips| inside_rounded(clips, visible))
}

/// A rectangular intersection can still be entirely outside a rounded scroll
/// mask. Test its nearest point to each clip center.
fn inside_rounded(clips: &[(Rect, CornerRadii)], visible: Rect) -> bool {
    clips.iter().all(|&(clip, radii)| {
        let center = clip.center();
        let nearest = Point::new(
            center.x.clamp(visible.origin.x, visible.width_end()),
            center.y.clamp(visible.origin.y, visible.height_end()),
        );
        crate::types::rect_contains_rounded(clip, radii, nearest)
    })
}

/// Per-node layout snapshot captured during the walk. The bridge
/// populates one [`NodeLayout`] per visible built-in node (View, Text,
/// Button) so future tooling (visual regression, devtools, focus
/// management) can introspect the laid-out geometry without re-running
/// the walker.
///
/// The walker records custom nodes too, including the border box of
/// opt-in containers. These entries survive scroll clipping so focus
/// navigation and scroll-into-view can use the full node geometry.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct NodeLayout {
    pub node: NodeId,
    pub rect: Rect,
}

/// Caller-supplied walker configuration.
///
/// `viewport` is the logical-pixel size of the surface to lay out
/// against. `theme` is consumed by value so the walker can hand a
/// shared `&WgpuTheme` to every node + extension renderer without
/// threading a lifetime through every internal helper. `text_system` is
/// the same text system the later render pass tessellates glyphs with
/// (#179 review follow-up) — `render_text` measures each node's real
/// wrapped line count against it, so the rect height it reserves and
/// what `tessellate_text` actually draws can never disagree. No `Debug`
/// derive: `&dyn TextSystem` isn't `Debug`.
///
/// `slug_font_id` (#311 review follow-up) is the same `FontId` the render
/// pass's `Renderer::set_slug_font` selects, or `None` for the bitmap
/// default. It must be threaded through here too, not just to the renderer:
/// `WgpuLeafMeasure::measure_text_inner` lays out each `Text` node's wrap
/// rect against *some* font's metrics before a single pixel is painted, and
/// if that measurement always assumed `FontId::BITMAP` while the render
/// pass actually draws Slug glyphs (whose widths differ from bitmap's), a
/// node's reserved rect can be narrower than what Slug needs — visibly
/// truncating or wrapping differently than measured, even though the
/// renderer itself never dropped a glyph.
#[derive(Clone, Copy)]
pub struct WalkOptions<'a> {
    pub viewport: Size,
    pub theme: WgpuTheme,
    pub text_system: &'a dyn TextSystem,
    pub slug_font_id: Option<FontId>,
    /// #434: the bold counterpart of `slug_font_id` — the `FontId` a
    /// `Text` node resolving to [`crate::types::FontWeight::Bold`] (a
    /// `font-semibold`/`font-bold` class) measures against, or `None` to
    /// fall back to `slug_font_id`'s own (regular) metrics when no bold
    /// face is registered. Mirrors `slug_font_id` field-for-field, same
    /// reasoning: the measurer must agree with whatever the render pass's
    /// `expand_slug_text` call actually paints bold text with.
    pub slug_font_id_bold: Option<FontId>,
    /// #434: the medium-weight counterpart of `slug_font_id` — the
    /// `FontId` [`WgpuTheme::button_style`]'s label always resolves to
    /// (shadcn renders Button labels at `font-medium` unconditionally,
    /// not via a class), or `None` to fall back to `slug_font_id`'s own
    /// (regular) metrics when no medium face is registered. Mirrors
    /// `slug_font_id_bold` field-for-field.
    pub slug_font_id_medium: Option<FontId>,
    /// Blink-timer phase (#351) for the currently-[`AppTree::focused_text_field`]
    /// — `render_text_field` paints a caret while this is `true` or
    /// reduced motion is enabled.
    /// Unrelated to `focused` itself: a field's input chrome stays steady
    /// (fill/stroke/placeholder) regardless of blink phase, only the caret
    /// bar it draws through [`crate::components::text_field_editable`]
    /// toggles. `true` is the correct default for every caller that has no
    /// blink timer of its own (every test, `examples/atoms-on-wgpu`,
    /// headless `walk_app_tree` callers) — it reproduces the pre-#351
    /// steady-caret behavior rather than silently going dark.
    pub caret_visible: bool,
    /// Text-field focus-ring color fade mix factor (#457) for the
    /// currently-[`AppTree::focused_text_field`] — `render_text_field`
    /// scales the halo alpha by this `[0, 1]` value
    /// (`0.0`: transparent halo, `1.0`: full halo), mirroring
    /// `caret_visible`'s own host-driven-timer shape but for a *oneshot*,
    /// non-boolean animation (`mikui_runtime::animation::focus_ring_fade`)
    /// instead of blink's repeating boolean one. Unrelated to `focused`
    /// itself: an unfocused field always paints its idle chrome directly,
    /// no interpolation. `1.0` is the correct default for every caller
    /// that has no fade timer of its own (every test,
    /// `examples/atoms-on-wgpu`, headless `walk_app_tree` callers) — it
    /// reproduces the pre-#457 instant-snap-to-focused behavior.
    /// Reduced motion also paints the fully focused state.
    pub focus_ring_fade_delta: f32,
    /// Live scroll offset per `ScrollArea` node (#328) — see
    /// [`WgpuRenderCtx::scroll_offsets`]'s doc comment. The common case
    /// (no live host, or nothing scrolled yet) passes an empty map; a
    /// real host (`WgpuApp`) owns one across frames, mutated by its own
    /// wheel-input handling.
    pub scroll_offsets: &'a HashMap<NodeId, f32>,
    /// The `NodeId` the real pointer currently hovers, if any (#294) — host
    /// side view state, same category as `scroll_offsets` above and never
    /// tree data (an `AppTree` has no pointer). `None` for a host with no
    /// pointer device, before the first `CursorMoved`, or whenever the
    /// cursor sits over nothing hoverable. `render_button` reads this to
    /// apply a `hover:` state-variant color override — see
    /// [`mikui_runtime::style`]'s module docs, "Backend wiring of state
    /// variants" section, for the `mikui-console`/`mikui-web` comparison.
    ///
    /// A real host (`WgpuApp`) only ever sets this to an enabled `Button`,
    /// or (#382) any other hit-testable node whose own `ResolvedStyle::hover`
    /// is `Some` (today, only `Card` — see `render_card`) — `WgpuApp::
    /// update_hovered_node`'s filter is exactly that disjunction. A `Button`
    /// needs no `hover:` class of its own to qualify (it always has a
    /// built-in `active_*` hover fallback, applied below), but a `Card` has
    /// no such fallback chrome, so admitting one with no declared override
    /// would change the *input* to every paint decision without changing a
    /// single pixel, which would otherwise rebuild the scene on every plain
    /// mouse move over unstyled content. A node with a shared hover
    /// presentation (`HoverFill`, `HoverForeground`, `HoverUnderline`) is
    /// admitted as well. Nothing here enforces that filter, though: a
    /// caller that hands in some other `NodeId` just gets a no-op
    /// `render_button`/`render_card` check (`ctx.hovered_node ==
    /// Some(node.id)` is false for every other node), not a crash — tests
    /// below rely on this to probe the exact-match condition directly.
    pub hovered_node: Option<NodeId>,
    /// The `NodeId` [`crate::pointer::PointerState::armed`] currently names,
    /// if any (#366) — host-side view state threaded through the same way
    /// `hovered_node` (#294) is. A change must flush [`WalkCache`]: a real
    /// host (`WgpuApp`) calls `mark_dirty` whenever its tracked armed
    /// `NodeId` changes. `render_button` reads
    /// this to paint `ButtonStyle::active_*` while the button is being
    /// pressed, taking precedence over the plain hover look (but not over
    /// a class-declared `hover:` color override — see `render_button`'s
    /// own fill-selection doc for the exact precedence).
    pub armed_node: Option<NodeId>,
    /// The `NodeId` the keyboard Tab-focus cycle currently sits on, if any
    /// (#388) — host-side view state threaded through the same way
    /// `hovered_node`/`armed_node` above are. The walk clears [`WalkCache`]
    /// when it changes; a real host (`WgpuApp`) also calls
    /// `mark_dirty` whenever its tracked focused `NodeId` changes (see
    /// `WgpuApp::apply_tab_press`). `render_button` reads this to paint
    /// the variant's `focus_ring_color` outset from the button, same
    /// mechanism `crate::components::button::emit_focus_ring` already
    /// renders for its own caller-supplied `focused` flag — this just
    /// wires a real keyboard-focus signal into it instead of an explicit
    /// per-call bool. `render_scroll_area` (#390) reads the same field to
    /// paint an equivalent ring *inset* from a Tab-focused `ScrollArea`'s
    /// own box — see that function's doc comment for why it insets rather
    /// than outsets like `render_button`'s.
    pub focused_node: Option<NodeId>,
    /// The REAL color behind the whole app tree, if this caller actually
    /// knows it (#506 review round 6) — seeds
    /// [`WgpuRenderCtx::current_background`], which a disabled `Button`
    /// with no ancestor `Card`/`bg-*` `View` dims directly against.
    ///
    /// `theme.tokens.surface` (round 5's own seed) was itself a guess:
    /// nothing in a real tree actually *paints* that token at the root
    /// (neither `examples/showcase-common` nor `examples/shadcn-parity`
    /// uses a `bg-background` class), so it's not what's really behind
    /// page-level content. The honest answer differs by host:
    ///
    /// - `WgpuApp` owning its own winit window really does clear to a
    ///   known, fixed color every frame (`render::clear_color`) — it
    ///   passes that same value here, so `Some(_)`. Any other `WgpuApp`
    ///   mode (headless smoke walk, or a host driving it through
    ///   `update_frame`/`set_surface_size` and rendering `scene()` itself
    ///   with a renderer this crate can't see) passes `None` — `WgpuApp`
    ///   has no way to know what, if anything, that caller clears to.
    /// - The embedded/web path (`EmbeddedRenderer`, ADR 0012 "borrowed,
    ///   never owned") never clears at all (`wgpu::LoadOp::Load`) —
    ///   whatever the host page already painted behind the canvas stays
    ///   there, and this renderer has no way to know what that is. `None`
    ///   here is the honest answer, not a bug to work around.
    ///
    /// `None` falls back to `theme.tokens.surface` (forced opaque) as a
    /// best-effort guess — better than nothing for a host that hasn't
    /// opted into the real value, but a disabled `Button` directly on an
    /// embedded host page may still dim against the wrong color. This is
    /// a known limitation of the embedded path, not something #506 (or
    /// this field) can fully solve.
    pub root_backdrop: Option<Color>,
    /// Which [`BlendSpace`] this walk's disabled-state bake (and the
    /// ambient-backdrop cascade feeding it) must blend in — the same
    /// space, with the same raw alpha, the render pipeline that will
    /// actually paint this frame already uses when it paints a layer
    /// enabled (#506 review round 8, correcting round 7's "sRGB
    /// unconditionally" claim, which was wrong for this crate's own
    /// native `Renderer`).
    ///
    /// Unlike `root_backdrop`, there's no honest "don't know" fallback
    /// here: every real paint pipeline blends in *some* concrete space, so
    /// a caller that doesn't know which one is simply wrong about its own
    /// renderer, not facing genuine ambiguity. `WgpuApp` passes
    /// [`BlendSpace::Linear`] in every one of its modes (windowed,
    /// host-embedding, windowless `capture_scene_rgba`) — all of them
    /// paint through this crate's own linear-light GPU blend (ADR 0006),
    /// confirmed for the windowless case via `capture.rs`'s own module
    /// docs (`capture_scene_rgba` "draws in linear light, matching the
    /// windowed `Renderer`'s own ... blend"). The embedded/web canvas path
    /// (`mikui-web`'s `CanvasApp`) passes whichever `EmbeddedColorSpace`
    /// it actually built its `EmbeddedRenderer` with — `SrgbDirect` for
    /// the common `EncodedUnorm` case (a non-sRGB canvas surface format,
    /// the overwhelming majority of real browsers today), `Linear` for
    /// the rarer case where the browser's negotiated surface format is
    /// itself sRGB-view.
    ///
    /// Governs how a disabled layer's real, enabled-looking appearance is
    /// computed — it does NOT govern the final group-opacity lerp toward
    /// the backdrop, which always runs in `BlendSpace::SrgbDirect`
    /// regardless of this field (#506 review round 10; see
    /// `components::disabled_dim`'s own doc).
    pub blend_space: BlendSpace,
}

/// Output of one [`walk_app_tree`] pass: the freshly built scene, the
/// per-frame hit-test list, and the per-node layout snapshots. Returned
/// as a single struct so callers consume the walker through one move
/// rather than juggling three out-parameters.
#[derive(Debug, PartialEq)]
pub struct WalkOutput {
    pub scene: Scene,
    pub hit_tests: Vec<HitTestEntry>,
    pub layouts: Vec<NodeLayout>,
    /// Every `ScrollArea` currently in the tree's offset actually used
    /// this walk, already clamped to `[0, content_len - viewport_len]`
    /// (#328) — see `apply_scroll_offsets`, which (#341 round 3) now
    /// reports one for every `ScrollArea` the tree currently has, not just
    /// the ones `WalkOptions::scroll_offsets` happened to mention; a
    /// never-yet-scrolled one simply gets `0.0`. A host that fed in an
    /// un-clamped, possibly-over-scrolled raw offset (e.g. after a fast
    /// wheel flick past the content's end, or a resize that shrank
    /// `content_len`) must write *this* map back as its new
    /// `WalkOptions::scroll_offsets` input for the next frame, not keep
    /// its own raw one — otherwise the stored value only ever grows, and
    /// scrolling back the other way does nothing visible until it works
    /// its way back under the real max. A `ScrollArea` id with no entry
    /// here is not a `ScrollArea` in the tree at all (or no longer is).
    pub scroll_offsets: HashMap<NodeId, f32>,
    /// Where each open list of a real Select was put, by its panel. A host
    /// keeps it with `set_list_state`, so that a scrolled list stays put.
    pub select_lists: Vec<(NodeId, mikui_core::components::select::ListState)>,
    /// Each live `ScrollArea`'s real content length (#335), the same
    /// value `apply_scroll_offsets` measured and `render_scroll_area`
    /// sized its scrollbar chrome from (via
    /// [`WgpuRenderCtx::scroll_content_lens`](crate::bridge::WgpuRenderCtx::scroll_content_lens)).
    /// A host needs this, alongside `scroll_offsets`, to recompute the
    /// exact track/thumb geometry [`crate::components::scroll_area_regions`]
    /// painted for drag/keyboard-paging hit-testing — same population rule
    /// as `scroll_offsets` (one entry per live `ScrollArea`).
    pub scroll_content_lens: HashMap<NodeId, f32>,
    /// Each live `ScrollArea`'s unified border-inset geometry (#513 review
    /// round 8) as of the last rebuild, from
    /// [`crate::components::ScrollAreaViewport`] — the single computation
    /// `apply_scroll_offsets` makes per `ScrollArea` (after every
    /// `ScrollArea`'s own content-shift has already been applied to the
    /// layout, so a nested `ScrollArea`'s own position here is already
    /// final — see that function's own doc comment), read back by
    /// `render_scroll_area` and by a host's own drag/keyboard-paging/
    /// scroll-into-view logic, so none of them separately re-derives "the
    /// rect" from the outer box, the container's corner radius, and the
    /// border width at its own call site (the bug pattern that recurred at
    /// a new call site every round from 3 through 8). Same population
    /// rule as `scroll_offsets`/`scroll_content_lens`: one entry per live
    /// `ScrollArea`, written back wholesale on every rebuild.
    pub scroll_viewports: HashMap<NodeId, crate::components::ScrollAreaViewport>,
    /// The focused editor's painted caret in window coordinates, also in its
    /// blink-off phase. `None` when no caret is on screen.
    pub caret_rect: Option<Rect>,
}

/// Per-call counters [`walk_app_tree_cached`] returns alongside its
/// [`WalkOutput`] (#229): `walked` is how many nodes the walker actually
/// recursed into (a cache miss, or caching disabled), `reused` is how many
/// were spliced from [`WalkCache`] instead. Both count subtree *roots* the
/// walker made a cache decision about, not every node transitively visited
/// — a reused `View` with fifty descendants counts once, not 51 times.
///
#[derive(Debug, Clone, Copy, Default)]
pub struct WalkStats {
    pub walked: u32,
    pub reused: u32,
}

#[derive(Default)]
struct WalkTraversal<'a> {
    counts: WalkStats,
    // Paint an elevated branch last at each level, keeping its transforms
    // and clipping ancestors intact. Layout positions stay in tree order.
    raised: std::collections::HashSet<NodeId>,
    /// The focused node and its ancestors.
    focus_path: std::collections::HashSet<NodeId>,
    saw_custom: bool,
    floating_clip_depth: usize,
    floating: Vec<FloatingPaint>,
    marks: frames::PaintMarks,
    preedit: Option<PreeditPaint<'a>>,
    logical_focus: Option<NodeId>,
    #[cfg(native_shell)]
    menubars: Option<&'a crate::app::menubar::Menubars>,
    /// The open lists of Selects, by panel.
    select_lists: Vec<(NodeId, mikui_core::components::select::ListState)>,
    // Private diagnostic admission, absent from production builds.
    #[cfg(test)]
    probe_separator: bool,
}

struct FloatingPaint {
    anchor: NodeId,
    primitives: Vec<Primitive>,
    hits: Vec<HitTestEntry>,
}

/// The mark of a text composition in the focused editor, whose tree text
/// already holds the composing text. All offsets are bytes of that text.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Composing {
    pub node: NodeId,
    pub range: (usize, usize),
    /// The clause the input method has selected, inside `range`.
    pub selection: Option<(usize, usize)>,
    /// Off while the input method asks for no caret. Read by a textarea.
    pub show_caret: bool,
}

/// What the text editors of one walk read and give back, kept on the registry
/// so that custom renderers reach it without a wider render context.
#[derive(Default)]
pub(crate) struct EditorPaint {
    pub composing: Option<Composing>,
    /// The focused editor and its painted caret, in window coordinates.
    pub caret: Option<(NodeId, Rect)>,
}

/// Where `local` shows if painted next: under the transforms and clips still
/// open in `scene`. `None` when nothing of it is on screen.
#[doc(hidden)]
pub fn painted_rect(scene: &Scene, local: Rect) -> Option<Rect> {
    use crate::types::{ActiveTransform, Primitive};
    let mut transforms = vec![ActiveTransform::IDENTITY];
    let mut clips = vec![Rect::new(Point::new(0.0, 0.0), scene.viewport)];
    let mut rounded: Vec<Option<(Rect, CornerRadii)>> = vec![None];
    for primitive in &scene.primitives {
        let active = *transforms.last()?;
        match primitive {
            Primitive::PushTransform(local) => transforms.push(active.compose_local(*local)),
            Primitive::PopTransform => {
                transforms.pop();
            }
            Primitive::PushClip(rect) | Primitive::PushClipRounded(rect, _) => {
                let shown = active.affine.transform_rect_bounds(*rect);
                clips.push(shown.intersect(*clips.last()?));
                // As the renderer does, a rotated clip keeps only its bounds.
                rounded.push(match primitive {
                    Primitive::PushClipRounded(_, radii) if active.affine.b == 0.0 => {
                        let scale = active.affine.a.abs();
                        let radii = CornerRadii {
                            top_left: radii.top_left * scale,
                            top_right: radii.top_right * scale,
                            bottom_right: radii.bottom_right * scale,
                            bottom_left: radii.bottom_left * scale,
                        };
                        Some((shown, radii))
                    }
                    _ => None,
                });
            }
            Primitive::PushSelectionPass(..) => {
                clips.push(*clips.last()?);
                rounded.push(None);
            }
            Primitive::PopClip => {
                clips.pop();
                rounded.pop();
            }
            _ => {}
        }
    }
    let shown = transforms
        .last()?
        .affine
        .transform_rect_bounds(local)
        .intersect(*clips.last()?);
    let open: Vec<_> = rounded.into_iter().flatten().collect();
    (shown.size.width > 0.0 && shown.size.height > 0.0 && inside_rounded(&open, shown))
        .then_some(shown)
}

pub(crate) struct PreeditPaint<'a> {
    pub node: NodeId,
    pub state: &'a crate::text_edit::TextEditState,
    pub show_caret: bool,
}

#[derive(Default)]
pub(crate) struct WalkPaint<'a> {
    pub text_offsets: Option<&'a HashMap<NodeId, [f32; 2]>>,
    pub popovers: Option<&'a mikui_core::components::popover::Popovers>,
    pub modal_viewport: Option<Rect>,
    pub dismissed_tooltip: Option<NodeId>,
    pub preedit: Option<PreeditPaint<'a>>,
    pub composing: Option<Composing>,
    /// The focus, where `WalkOptions::focused_node` holds only the node that
    /// gets a ring. `None` when the two are one.
    pub logical_focus: Option<Option<NodeId>>,
    /// Whether what shows the frame mixes a scrim through the target's alpha.
    pub scrim_in_alpha: bool,
    /// Where fixed panels, popovers and tooltips stay, when dialogs are
    /// centred in another viewport.
    pub anchor_viewport: Option<Rect>,
    /// The selectable text of the window: what to highlight, and where each
    /// selectable text was painted.
    pub selection: Option<&'a mut selection::TextSelectionFrame>,
    // Only WgpuApp owns the trigger strip and its popup.
    #[cfg(native_shell)]
    pub menubars: Option<&'a crate::app::menubar::Menubars>,
}

/// Lay a dialog out centred in `window`, or in the part a person can see when
/// it would otherwise reach outside that.
fn in_reach<T>(
    window: Rect,
    seen: Option<Rect>,
    mut insert: impl FnMut(mikui_layout::Rect) -> Option<(mikui_layout::Rect, T)>,
) -> Option<(mikui_layout::Rect, T)> {
    let bounds = |rect: Rect| {
        mikui_layout::Rect::new(
            mikui_layout::Point::new(rect.origin.x, rect.origin.y),
            mikui_layout::Size::new(rect.size.width, rect.size.height),
        )
    };
    let placed = insert(bounds(window));
    let Some(seen) = seen.filter(|seen| *seen != window) else {
        return placed;
    };
    let inside = placed.as_ref().is_some_and(|(panel, _)| {
        panel.origin.x >= seen.origin.x - 0.5
            && panel.origin.y >= seen.origin.y - 0.5
            && panel.origin.x + panel.size.width <= seen.origin.x + seen.size.width + 0.5
            && panel.origin.y + panel.size.height <= seen.origin.y + seen.size.height + 0.5
    });
    if inside {
        placed
    } else {
        insert(bounds(seen)).or(placed)
    }
}

/// Everything a cache hit needs to match exactly — see the module docs'
/// "Per-subtree dirty tracking" section for why this is an exact match
/// rather than a translate-and-reuse. `Eq`-by-value on `f32` fields is
/// intentional: both sides of the comparison are the literal result of
/// the same deterministic arithmetic run twice, never an independently
/// measured or rounded quantity, so there is no NaN/epsilon concern here.
///
/// `rect` replaced the pre-#287 `content_x`/`cursor_y`/`content_width`
/// triple: now that [`mikui_layout::compute_layout`] computes every node's
/// absolute rect in its own upfront pass, the node's own final rect is the
/// one piece of layout context a cache hit needs to reproduce — it already
/// subsumes position *and* the width the node was laid out against.
#[derive(Debug, Clone, Copy, PartialEq)]
struct CacheKey {
    // A direction change can leave both the descendant revision and
    // border box unchanged while moving its glyphs or children.
    rtl: bool,
    subtree_revision: u64,
    rect: Rect,
    foreground: Color,
    background: Color,
    /// #506 review round 10: a cache entry built under one `BlendSpace`
    /// bakes disabled-state colors for that pipeline specifically — reusing
    /// it after `WalkOptions::blend_space` changes would replay colors
    /// baked for the wrong renderer.
    blend_space: BlendSpace,
    /// #533 review round 3: a cache entry built with disabled-layer support
    /// bakes a disabled button's *enabled*-look colors wrapped in `PushLayer`/`PopLayer`
    /// markers, on the assumption the renderer that walks this subtree
    /// knows how to composite them. Reusing that entry for a caller with
    /// the capability now `false` (or vice versa) replays markers the
    /// embedded/web renderer silently ignores — painting a disabled button
    /// at full, undimmed strength instead of falling back to the
    /// CPU-dimmed primitives the `false` path would have produced fresh.
    supports_disabled_layers: bool,
    /// Zero except on the paths to selected texts, where it changes with the
    /// selection.
    selection: u64,
    /// `None` except on the path to the focused node, where it is what the open
    /// clips leave: the form of a focus ring depends on it.
    ring_clip: Option<Rect>,
}

/// One cached subtree: the exact context it was built under (`CacheKey`)
/// and the primitives/hit-entries/layouts it appended — captured as the
/// slice appended between entering and leaving the subtree, so splicing
/// them back in reproduces the exact paint/hit-test order a real re-walk
/// would have produced.
struct CacheEntry {
    key: CacheKey,
    primitives: Vec<Primitive>,
    hits: Vec<HitTestEntry>,
    layouts: Vec<NodeLayout>,
    marks: frames::PaintMarks,
    /// How the selectable texts in it are laid out.
    texts: Vec<(NodeId, selection::Painted)>,
}

/// Persistent, caller-owned cache backing [`walk_app_tree_cached`] (#229).
/// Keyed by [`NodeId`] — holds at most one entry per node that has ever
/// been a cache-miss candidate and is still live in the tree. `WgpuApp`
/// owns one for the life of the app; tests construct their own with
/// [`WalkCache::new`].
///
/// #298: a removed node's exact `(index, generation)` key can never be
/// looked up again — [`AppTree::remove_node`] bumps the freed slot's
/// generation at removal time, and a later `alloc_node` reuse of that same
/// slot mints a different `NodeId` — so nothing would otherwise ever evict
/// its entry; `Self::prune_removed` is what does.
///
/// A theme or viewport change is not part of the per-node cache key (every
/// entry would otherwise need to carry both, just to invalidate on the rare
/// frame they change): [`walk_app_tree_cached`] instead flushes the whole
/// cache up front whenever either differs from the last call, or whenever
/// [`AppTree::epoch`] has moved (the coarse "something changed outside the
/// tracked setters" signal — see that method's docs).
///
/// The cache also flushes on font registry or explicit face changes, and when
/// the focused component highlights a different button.
///
/// A change of `WalkOptions::hovered_node` needs no `mark_dirty`: the cache
/// remembers the last hovered node and evicts the entries of the old and the
/// new one and of all their ancestors, whose entries hold the child's
/// primitives. What a descendant takes from a hovered ancestor is its
/// inherited colors, which are part of the key. A container that reads the
/// hover of a node inside it (the field card, the attachment card) is one of
/// those ancestors. A paint must not read the hover of a node it does not
/// contain, unless it is outside the cache (the automatic tooltip) or in a
/// `Custom` subtree, which is never cached.
#[derive(Default)]
pub struct WalkCache {
    entries: HashMap<NodeId, CacheEntry>,
    last_epoch: Option<u64>,
    last_viewport: Option<Size>,
    last_theme: Option<WgpuTheme>,
    last_font_registry_revision: Option<FontRegistryRevision>,
    last_text_faces: TextFaces,
    /// Underlines stand on pixel rows.
    last_device_pixel_ratio: f32,
    last_highlighted_node: Option<NodeId>,
    last_hovered_node: Option<NodeId>,
    /// A walk of this app has captured a snapshot, so every entry it makes
    /// from then on keeps the paint marks the next one needs.
    publishes: bool,
    #[cfg(test)]
    custom_probe: Option<custom_cache_probe::Probe>,
    #[cfg(test)]
    copy_probe: Option<copy_cache_probe::Tape>,
}

impl WalkCache {
    pub fn new() -> Self {
        Self::default()
    }

    /// Drop every entry, keeping what is known about the app.
    #[cfg(native_shell)]
    pub(crate) fn flush(&mut self) {
        *self = Self {
            publishes: self.publishes,
            ..Self::default()
        };
    }

    /// Whether there are entries, and whether any was made to keep marks.
    #[cfg(all(test, native_shell))]
    pub(crate) fn kept_marks(&self) -> (bool, bool) {
        let any = self.entries.values().any(|entry| entry.marks.kept());
        (!self.entries.is_empty(), any)
    }

    #[allow(clippy::too_many_arguments)] // Each is one thing a kept entry depends on.
    fn invalidate_if_stale(
        &mut self,
        epoch: u64,
        viewport: Size,
        theme: WgpuTheme,
        font_registry_revision: FontRegistryRevision,
        text_faces: TextFaces,
        device_pixel_ratio: f32,
        highlighted_node: Option<NodeId>,
    ) {
        let stale = self.last_epoch != Some(epoch)
            || self.last_viewport != Some(viewport)
            || self.last_theme != Some(theme)
            || self.last_font_registry_revision != Some(font_registry_revision)
            || self.last_text_faces != text_faces
            || self.last_device_pixel_ratio != device_pixel_ratio
            || self.last_highlighted_node != highlighted_node;
        if stale {
            self.entries.clear();
            self.last_epoch = Some(epoch);
            self.last_viewport = Some(viewport);
            self.last_theme = Some(theme);
            self.last_font_registry_revision = Some(font_registry_revision);
            self.last_text_faces = text_faces;
            self.last_device_pixel_ratio = device_pixel_ratio;
            self.last_highlighted_node = highlighted_node;
        }
    }

    /// Evict what a hover change can repaint: the entries of the node that
    /// lost the pointer, of the one that gained it, and of their ancestors.
    fn evict_hovered(&mut self, tree: &AppTree, hovered: Option<NodeId>) {
        if self.last_hovered_node == hovered {
            return;
        }
        for start in [self.last_hovered_node, hovered].into_iter().flatten() {
            let mut next = Some(start);
            while let Some(id) = next {
                self.entries.remove(&id);
                next = tree.get(id).and_then(|node| node.parent);
            }
        }
        self.last_hovered_node = hovered;
    }

    /// Evict every entry whose `NodeId` no longer resolves against `tree`
    /// (#298) — the node was removed via [`AppTree::remove_node`] since
    /// this entry was captured, or the slot it occupied was recycled into
    /// an unrelated node with a newer generation. `AppTree::remove_node`
    /// never bumps [`AppTree::epoch`] (only `AppTree::mark_dirty` does —
    /// removal instead routes through the fine-grained `touch` path that
    /// bumps the *parent*'s `subtree_revision`), so [`Self::invalidate_if_stale`]'s
    /// wholesale flush does not fire on a plain removal and cannot be
    /// relied on to reclaim this entry. Run on every incremental walk,
    /// independent of whether a removal actually happened this frame —
    /// cheap relative to the walk itself (one `AppTree::get` per entry,
    /// same cost as every per-node cache lookup the walk already does),
    /// and exactly what keeps a long-running remove/add cycle (e.g. a list
    /// view's rows) from growing `entries` without bound.
    fn prune_removed(&mut self, tree: &AppTree) {
        self.entries.retain(|id, _| tree.get(*id).is_some());
    }
}

/// Floor under a button's measured-label width (label + theme padding)
/// so a one-character label (or an empty one) still paints a tappable
/// button rather than collapsing to the label's own tiny width.
const BUTTON_MIN_WIDTH_PX: f32 = 64.0;

/// [`mikui_layout::LeafMeasure`] implementation wrapping the same
/// `&dyn TextSystem` [`WalkOptions::text_system`] carries, plus the
/// theme button height/padding it needs for [`Self::measure_button`] —
/// promoted from the sketch `crates/graphics/tests/mikui_layout_interop.rs`
/// proved compatible for issue #63 (that test now builds this same type
/// instead of its own copy), now the walker's real leaf measurer (#287).
/// `pub` so the interop test (and any other caller that wants the exact
/// measurer `walk_app_tree` itself uses) can build one directly.
pub struct WgpuLeafMeasure<'a> {
    pub theme: &'a WgpuTheme,
    pub text_system: &'a dyn TextSystem,
    /// Mirrors [`WalkOptions::slug_font_id`] (#311 review follow-up): the
    /// `FontId` this measurer lays out against, or `None` for
    /// `FontId::BITMAP`. Must agree with whatever `Renderer::set_slug_font`
    /// actually selects for the render pass — a measurer that always
    /// assumed bitmap metrics while Slug (different glyph widths) painted
    /// the result could reserve a rect too narrow for what Slug renders,
    /// silently truncating or re-wrapping text the walker never flagged as
    /// overflowing.
    pub slug_font_id: Option<FontId>,
    /// Mirrors [`WalkOptions::slug_font_id_bold`] (#434) the same way
    /// `slug_font_id` mirrors [`WalkOptions::slug_font_id`].
    pub slug_font_id_bold: Option<FontId>,
    /// Mirrors [`WalkOptions::slug_font_id_medium`] (#434) the same way
    /// `slug_font_id` mirrors [`WalkOptions::slug_font_id`].
    pub slug_font_id_medium: Option<FontId>,
    /// Mirrors [`WalkOptions::viewport`]'s width (#437): the same
    /// logical-pixel width `measure_text_field` resolves
    /// [`WgpuTheme::input_for_viewport`] against, so the box it reserves
    /// never disagrees with the font size `render_text_field` actually
    /// paints at for the same frame.
    pub viewport_width: f32,
}

impl WgpuLeafMeasure<'_> {
    fn text_faces(&self) -> TextFaces {
        TextFaces {
            regular: self.slug_font_id,
            bold: self.slug_font_id_bold,
            medium: self.slug_font_id_medium,
        }
    }

    fn prepare_rich_text(
        &self,
        text: &mikui_runtime::rich_text::RichText,
        variant: TextVariant,
        style: &ResolvedStyle,
        paragraph: Option<&Paragraph>,
    ) -> PreparedRichText {
        let font_size = text_font_size_px(variant, style);
        PreparedRichText::new(
            text,
            self.text_system,
            self.text_faces(),
            resolved_font_weight(style),
            font_size,
            resolved_line_height_px(font_size, style, paragraph),
        )
    }

    fn measure_rich_paragraph(
        &self,
        text: &mikui_runtime::rich_text::RichText,
        variant: TextVariant,
        style: &ResolvedStyle,
        max_width_px: Option<f32>,
        paragraph: Option<&Paragraph>,
    ) -> Measured {
        let layout = self
            .prepare_rich_text(text, variant, style, paragraph)
            .layout(max_width_px, TextAlign::Start);
        let (top, bottom) =
            text_border_insets_px(style, self.theme.tokens.spacing.stroke_width_hairline);
        Measured::new(
            max_width_px.map_or(layout.width, |width| width.max(0.0)),
            layout.height + top + bottom,
        )
    }

    /// Measures `content` the same way [`wrapped_line_count`]'s pre-#287
    /// call site did: identical [`LayoutSpec`] (`font_id` matches
    /// [`Self::slug_font_id`], falling back to the bitmap-only default when
    /// `None` — #311 review follow-up; previously always bitmap-only),
    /// `max_lines: None` so this call learns the *unclamped* line count),
    /// identical width constraint. `max_width_px: Some(w)` (this node is
    /// being sized within a known box, the common case for a block `Text`)
    /// reports `w` itself as the width — matching the pre-#287 walker's
    /// "a `Text` rect always spans its full available width" behavior,
    /// which is what lets `text-center` center glyphs within that box.
    /// `max_width_px: None` (a Row container's flex-basis query, per the
    /// trait's own docs) reports the real max-content (never-wrapped)
    /// width instead, since a basis query needs the leaf's *intrinsic*
    /// size, not an available-space echo.
    /// `weight` is the weight the *paint* path will actually use for this
    /// same content — passed in rather than resolved from `style` here, so
    /// `measure_button`/`measure_text_field` (whose paint paths,
    /// `render_button`/`render_text_field`, never read `style`'s own
    /// `font_semibold`/`font_bold` at all) can't drift from what
    /// `resolved_font_weight(style)` would compute for an unrelated node.
    /// Only `measure_text` (mirroring `render_text`) resolves weight from
    /// `style` itself.
    fn measure_text_inner(
        &self,
        content: &str,
        variant: TextVariant,
        style: &ResolvedStyle,
        max_width_px: Option<f32>,
        weight: FontWeight,
        paragraph: Option<&Paragraph>,
    ) -> Measured {
        let font_size = text_font_size_px(variant, style);
        let line_height = resolved_line_height_px(font_size, style, paragraph);
        let align = if style.text_center {
            TextAlign::Center
        } else {
            TextAlign::Start
        };
        let mut measured =
            self.measure_sized_text(content, font_size, line_height, align, max_width_px, weight);
        // #505 review follow-up: a CSS border always grows an auto-height
        // box's total height (it sits outside the padding, not inside the
        // content area) — `render_text_borders`' hairline paints *within*
        // whatever rect it's handed, so without this the leaf's own
        // reserved box never had room for it; see `text_border_insets_px`.
        let (border_top, border_bottom) =
            text_border_insets_px(style, self.theme.tokens.spacing.stroke_width_hairline);
        measured.size.height += border_top + border_bottom;
        measured
    }

    /// [`Self::measure_text_inner`]'s glyph-layout core, factored out (#437)
    /// so a caller with an explicit `font_size_px`/`line_height_px` already
    /// in hand — [`Self::measure_text_field`], against
    /// [`WgpuTheme::input_for_viewport`]'s resolved [`TextStyle`] — doesn't
    /// have to round-trip through a [`TextVariant`] it doesn't have (and
    /// `measure_text_field` calling `measure_text_inner(.., TextVariant::Body,
    /// ..)` pre-#437 was exactly the bug: `text_font_size_px(Body, style)`
    /// resolves a flat 16px unrelated to [`WgpuTheme::input`]'s own
    /// 14px/16px — so a content-driven field's reserved width disagreed
    /// with the font size `render_text_field` actually painted at,
    /// regardless of viewport).
    fn measure_sized_text(
        &self,
        content: &str,
        font_size_px: f32,
        line_height_px: f32,
        align: TextAlign,
        max_width_px: Option<f32>,
        weight: FontWeight,
    ) -> Measured {
        // #434: measure against the same face `expand_text_primitive` will
        // actually paint this weight with — a bold/medium-resolving
        // `FontId` falling back to `slug_font_id` (not `FontId::BITMAP`)
        // when the weight's own face isn't registered mirrors that
        // function's own fallback.
        let font_id = self
            .text_faces()
            .for_weight(weight)
            .unwrap_or(FontId::BITMAP);
        let spec = LayoutSpec {
            font_id,
            font_generation: 0,
            font_size_px,
            line_height_px,
            align: map_align(align),
            max_lines: None,
            hinting: HintingMode::None,
            variations: VariationSettings::empty(),
            synthesis_flags: 0,
        };
        // #453: no floor here — `self.text_system.layout`'s own wrap path
        // (`wrap_paragraph_by_width`/`wrap_width_based` in
        // `mikui_text::composite`) already filters out any non-finite or
        // non-positive width as "unconstrained" (`w.is_finite() && *w > 0.0`).
        // A degenerate leaf whose padding alone consumes its entire offered
        // width reaches this call with `max_width_px == Some(0.0)` (`flex.rs`'s
        // `Text` arm clamps `inner_avail_width` at `0.0`, never negative) —
        // flooring that to `Some(1.0)` used to make *this* call wrap
        // aggressively (many single-character lines) while `tessellate_text`'s
        // own re-layout of the same stored width took the unfloored `Some(0.0)`
        // straight to the same filter and got the *other* answer (one
        // unconstrained line), so the box reserved far more height than the
        // single line actually painted ever used. Passing `max_width_px`
        // through unfloored makes this call hit the identical filter
        // `tessellate_text` hits, so both agree on "no room at all" meaning
        // one unconstrained line, not a many-line wrap neither side's
        // rendering ever produces.
        let runs = self.text_system.layout(content, &spec, max_width_px);

        // A single visual line can be split into multiple `LayoutRun`s when
        // a Slug run and a bitmap-fallback run alternate within it (e.g.
        // around a character the Slug face can't map — #171/#182's
        // mixed-fallback contract). Every run belonging to the same line
        // shares the same `line_y_baseline_px` (the SFNT provider stamps it
        // uniformly per line — see `push_line_runs`), but each run's own
        // `LayoutGlyph::x_px` is relative to *that run's own* origin, not
        // the line's (`"Absolute x within the parent run = pen − run
        // origin"`). #311 review follow-up: the previous reduction —
        // `runs.len()` lines (treating every run as its own line, so a
        // 3-run single line measured as 3 stacked lines) and a flat max
        // over `glyph.x_px + glyph.x_advance_px` (ignoring `run.origin_x_px`,
        // so a later run's glyphs measured as if the run started at x=0) —
        // simultaneously undercounted a multi-run line's width (truncation
        // risk once the real, wider line is rendered) and overcounted its
        // height (wasted layout space). Grouping by `line_y_baseline_px`
        // and offsetting each run's own extent by `run.origin_x_px` fixes
        // both; it is a no-op where every line is already exactly one run
        // (bitmap-only text, or any line with no fallback split).
        let mut natural_width = 0.0_f32;
        for run in &runs {
            let run_extent = run
                .glyphs
                .iter()
                .map(|g| g.x_px + g.x_advance_px)
                .fold(0.0_f32, f32::max);
            natural_width = natural_width.max(run.origin_x_px + run_extent);
        }
        let width = max_width_px.map(|w| w.max(0.0)).unwrap_or(natural_width);
        let height = line_height_px * (balance::line_count(&runs).max(1) as f32);
        Measured::new(width, height)
    }
}

impl WgpuLeafMeasure<'_> {
    /// The width to wrap a balanced text at, for measurement and paint alike.
    fn balanced_width(
        &self,
        tree: &AppTree,
        id: NodeId,
        text: &mikui_runtime::TextProps,
        style: &ResolvedStyle,
        width: f32,
    ) -> Option<f32> {
        let paragraph = tree.presentation::<Paragraph>(id);
        let balanced = paragraph.is_some_and(|paragraph| paragraph.balance)
            || tree
                .presentation::<mikui_style::element::BalancedText>(id)
                .is_some_and(|balanced| balanced.applies(self.viewport_width));
        if !balanced
            || tree
                .presentation::<mikui_style::element::PreformattedText>(id)
                .is_some()
        {
            return None;
        }
        // A clamped text that does not fit is cut as it wraps greedily.
        let max_lines = tree
            .presentation::<mikui_style::element::LineClamp>(id)
            .map_or(mikui_style::element::BalancedText::MAX_LINES, |lines| {
                usize::from(lines.0.get()).min(mikui_style::element::BalancedText::MAX_LINES)
            });
        let weight = resolved_font_weight(style);
        let font_size = text_font_size_px(text.variant, style);
        let spec = LayoutSpec {
            font_id: self
                .text_faces()
                .for_weight(weight)
                .unwrap_or(FontId::BITMAP),
            font_size_px: font_size,
            line_height_px: resolved_line_height_px(font_size, style, paragraph),
            ..LayoutSpec::default()
        };
        if let Some(rich) = tree.rich_text(id) {
            let key = balance::Key::new(
                self.text_system,
                &spec,
                width,
                max_lines,
                format!("{:?}{rich:?}", self.text_faces()),
            );
            let prepared = std::cell::OnceCell::new();
            let prepared = || {
                prepared
                    .get_or_init(|| self.prepare_rich_text(rich, text.variant, style, paragraph))
            };
            // The box keeps the height of the full width, so a width at which
            // taller runs need more is no candidate.
            let height = std::cell::OnceCell::new();
            return balance::wrap_width(
                key,
                width,
                max_lines,
                || prepared().min_content_width(),
                |at| {
                    let layout = prepared().layout(Some(at), TextAlign::Start);
                    let full = *height
                        .get_or_init(|| prepared().layout(Some(width), TextAlign::Start).height);
                    if layout.height > full + 0.01 {
                        usize::MAX
                    } else {
                        layout.lines
                    }
                },
            );
        }
        let content = text.content.as_str();
        balance::wrap_width(
            balance::Key::new(
                self.text_system,
                &spec,
                width,
                max_lines,
                content.to_owned(),
            ),
            width,
            max_lines,
            // Per line: right-to-left text is shaped one line at a time.
            || {
                content
                    .split('\n')
                    .map(|line| {
                        balance::widest_word(line, &self.text_system.layout(line, &spec, None))
                    })
                    .fold(0.0, f32::max)
            },
            |width| balance::line_count(&self.text_system.layout(content, &spec, Some(width))),
        )
    }
}

impl LeafMeasure for WgpuLeafMeasure<'_> {
    fn balanced_wrap_width(
        &self,
        tree: &AppTree,
        id: NodeId,
        text: &mikui_runtime::TextProps,
        style: &ResolvedStyle,
        width_px: f32,
    ) -> Option<f32> {
        self.balanced_width(tree, id, text, style, width_px)
    }

    fn measure_text(
        &self,
        content: &str,
        variant: TextVariant,
        style: &ResolvedStyle,
        max_width_px: Option<f32>,
    ) -> Measured {
        self.measure_text_inner(
            content,
            variant,
            style,
            max_width_px,
            resolved_font_weight(style),
            None,
        )
    }

    fn measure_text_leaf(
        &self,
        tree: &AppTree,
        id: NodeId,
        text: &mikui_runtime::TextProps,
        style: &ResolvedStyle,
        max_width_px: Option<f32>,
    ) -> Measured {
        self.measure_text_inner(
            &text.content,
            text.variant,
            style,
            max_width_px,
            resolved_font_weight(style),
            tree.presentation::<Paragraph>(id),
        )
    }

    fn measure_rich_text(
        &self,
        text: &mikui_runtime::rich_text::RichText,
        variant: TextVariant,
        style: &ResolvedStyle,
        max_width_px: Option<f32>,
    ) -> Measured {
        self.measure_rich_paragraph(text, variant, style, max_width_px, None)
    }

    fn measure_rich_text_leaf(
        &self,
        tree: &AppTree,
        id: NodeId,
        text: &mikui_runtime::rich_text::RichText,
        variant: TextVariant,
        style: &ResolvedStyle,
        max_width_px: Option<f32>,
    ) -> Measured {
        let paragraph = tree.presentation::<Paragraph>(id);
        self.measure_rich_paragraph(text, variant, style, max_width_px, paragraph)
    }

    fn min_content_rich_text_width(
        &self,
        text: &mikui_runtime::rich_text::RichText,
        variant: TextVariant,
        style: &ResolvedStyle,
    ) -> f32 {
        self.prepare_rich_text(text, variant, style, None)
            .min_content_width()
    }

    /// Button width is always content-driven (label width + theme
    /// horizontal padding, floored at `BUTTON_MIN_WIDTH_PX`) regardless
    /// of `max_width_px` — a button never stretches to fill its container,
    /// matching the pre-#287 walker's `render_button`. Height/padding come
    /// from `self.theme` rather than a hardcoded placeholder (#287
    /// acceptance criterion), so `walk_app_tree`'s painted button and this
    /// measurer's reserved layout box can never disagree.
    fn measure_button(
        &self,
        label: &str,
        variant: ButtonVariant,
        style: &ResolvedStyle,
        _max_width_px: Option<f32>,
    ) -> Measured {
        let button = self
            .theme
            .button_style(map_button_variant(variant), ButtonSize::Default);
        let label_style = button.label_style;
        // Retain explicit typography classes' effect on intrinsic width.
        let font_size = if style.text_size.is_some() {
            text_font_size_px(TextVariant::Label, style)
        } else {
            label_style.font_size_px
        };
        let line_height = if style.leading_variant().is_some() || style.text_size.is_some() {
            resolved_line_height_px(font_size, style, None)
        } else {
            label_style.line_height_px
        };
        let label_width = self
            .measure_sized_text(
                label,
                font_size,
                line_height,
                TextAlign::Start,
                None,
                if style.font_normal {
                    FontWeight::Regular
                } else {
                    label_style.weight
                },
            )
            .size
            .width;
        let width = (label_width + button.padding_x * 2.0).max(BUTTON_MIN_WIDTH_PX);
        Measured::new(width, self.theme.tokens.spacing.button_height)
    }

    fn measure_button_node(
        &self,
        button: &mikui_runtime::ButtonProps,
        style: &ResolvedStyle,
        max_width_px: Option<f32>,
    ) -> Measured {
        let Some(parts) = button
            .details
            .as_deref()
            .and_then(|details| SizedButton::new(details, &button.label, style, self))
        else {
            return self.measure_button(&button.label, button.variant, style, max_width_px);
        };
        Measured::new(parts.width, parts.metrics.height as f32)
    }

    /// A time field keeps room for its whole time, as the browser's does.
    fn text_field_min_width(
        &self,
        field: &mikui_runtime::TextFieldProps,
        style: &ResolvedStyle,
    ) -> Option<f32> {
        // The browser's three time segments have 1px on each side.
        const SEGMENTS_PX: f32 = 6.0;
        (field.kind == mikui_runtime::TextFieldKind::Time).then(|| {
            let padded = self
                .measure_text_field("00:00:00", "", style, None)
                .size
                .width;
            padded - 2.0 * input_group::TIME_FIELD_PAD_TRIM_PX + SEGMENTS_PX
        })
    }

    /// A `TextField`'s height is fixed (#433: `theme.tokens.spacing.input_height`,
    /// matching shadcn `Input`'s `h-9` — previously derived from
    /// `InputStyle`'s line-height + padding, which landed short of the real
    /// recipe's fixed box), the same box `render_text_field` paints; its
    /// width is normally container-driven (`max_width_px: Some`, a real
    /// `<input>` stretches to fill its row) — only a `None` max-content
    /// query (a Row's flex-basis measurement) falls back to content-driven
    /// sizing, against whichever of `value`/`placeholder` is wider. Resolves
    /// `input_style` via [`WgpuTheme::input_for_viewport`] against
    /// `viewport_width` (#437), not the desktop-only [`WgpuTheme::input`] —
    /// so a content-driven field's reserved width is measured against the
    /// same `text_style.font_size_px`/`line_height_px`
    /// `render_text_field` actually paints with this frame, whichever
    /// breakpoint branch that is (see `measure_sized_text`'s own
    /// doc for the bug this closes).
    fn measure_text_field(
        &self,
        value: &str,
        placeholder: &str,
        _style: &ResolvedStyle,
        max_width_px: Option<f32>,
    ) -> Measured {
        let input_style = self.theme.input_for_viewport(false, self.viewport_width);
        let height = self.theme.tokens.spacing.input_height;
        match max_width_px {
            Some(width) => Measured::new(width, height),
            None => {
                // #437: measure against `input_style.text_style`'s own
                // font size/line-height, not a `TextVariant`-derived one —
                // `render_text_field` never reads `_style`'s resolved
                // weight *or* `TextVariant::Body`'s flat (viewport-
                // independent) 16px at all, it always paints at
                // `WgpuTheme::input_for_viewport`'s own resolved
                // `text_style`, so measuring against anything else is
                // exactly the "measured box disagrees with painted font
                // size" bug this issue exists to close (pre-#437, this
                // measured a fixed `TextVariant::Body` size — 16px,
                // unrelated to `WgpuTheme::input`'s 14px `md:text-sm` —
                // regardless of viewport). Regular weight, same reasoning
                // as `measure_button`'s fixed `Medium` above: the paint
                // path never resolves a weight from `_style` either.
                let text_style = input_style.text_style;
                let value_width = self
                    .measure_sized_text(
                        value,
                        text_style.font_size_px,
                        text_style.line_height_px,
                        TextAlign::Start,
                        None,
                        crate::types::FontWeight::Regular,
                    )
                    .size
                    .width;
                let placeholder_width = self
                    .measure_sized_text(
                        placeholder,
                        text_style.font_size_px,
                        text_style.line_height_px,
                        TextAlign::Start,
                        None,
                        crate::types::FontWeight::Regular,
                    )
                    .size
                    .width;
                let content_width = value_width.max(placeholder_width);
                Measured::new(
                    content_width + input_style.padding.left + input_style.padding.right,
                    height,
                )
            }
        }
    }

    /// Mirrors `bridge.rs::builtins::BadgeRenderer`'s own `width`/`height`
    /// prop defaults — a `badge` custom node's own natural content box as
    /// of #654 (real-glyph-measured label width/height, not the flat
    /// `(80, 22)` every badge used to get regardless of label length) —
    /// so a `badge` custom node reserves the same box in the flex layout
    /// that `BadgeRenderer::render` actually paints into. `segmented_select`
    /// keeps its own fixed-per-option default below; every other `Custom`
    /// type (including `dot`, which has no width/height props and painted
    /// zero cursor advance pre-#287) contributes no size, matching the
    /// trait's own default.
    fn measure_custom_leaf(
        &self,
        tree: &AppTree,
        id: NodeId,
        type_name: &str,
        props: &serde_json::Value,
        style: &ResolvedStyle,
        max_width_px: Option<f32>,
    ) -> Measured {
        let Some(metrics) = tree.presentation::<mikui_style::element::LabelBox>(id) else {
            return self.measure_custom(type_name, props, style, max_width_px);
        };
        let picker = tree
            .get(id)
            .is_some_and(mikui_core::components::calendar::is_picker);
        let weight = if picker {
            crate::types::FontWeight::Medium
        } else {
            crate::types::FontWeight::Regular
        };
        let width = mikui_layout::explicit_width_px(style).unwrap_or_else(|| {
            let label = metrics
                .labels
                .iter()
                .map(|label| {
                    self.measure_sized_text(
                        label,
                        metrics.font_size,
                        metrics.line_height,
                        TextAlign::Start,
                        None,
                        weight,
                    )
                    .size
                    .width
                })
                .fold(0., f32::max);
            // A list's trigger is as wide as its label, not the next whole
            // pixel; the margin keeps the label from being cut by rounding.
            let exact = picker || mikui_core::components::select::is_list(props);
            let label = if type_name == "select" && exact {
                label + 0.01
            } else {
                label.ceil()
            };
            label + metrics.inline_inset
        });
        Measured::new(
            width.min(max_width_px.unwrap_or(f32::INFINITY)),
            metrics.height,
        )
    }

    fn measure_custom(
        &self,
        type_name: &str,
        props: &serde_json::Value,
        style: &ResolvedStyle,
        _max_width_px: Option<f32>,
    ) -> Measured {
        if type_name == crate::components::navigation_menu::retained::MENU {
            return crate::components::navigation_menu::retained::measure(
                props,
                style,
                _max_width_px,
            );
        }
        if type_name == "chart" {
            return crate::components::chart::measure(style, _max_width_px, props);
        }
        if type_name == "chart_tooltip" {
            return crate::components::chart::measure_tooltip(props, _max_width_px);
        }
        if type_name == "progress" {
            return crate::components::progress_bar::measure(style, _max_width_px);
        }
        if type_name == "menu_list" {
            let menu = mikui_core::components::menu_list::model(props);
            let body = self.theme.body_style();
            let padding = self.theme.panel_compact().padding;
            let width = menu
                .items()
                .iter()
                .map(|item| {
                    crate::components::measure_label_width(
                        self.text_system,
                        self.slug_font_id.unwrap_or(FontId::BITMAP),
                        body.font_size_px,
                        body.line_height_px,
                        item.label(),
                    )
                })
                .fold(0.0_f32, f32::max)
                + padding.left
                + padding.right
                + 20.0;
            return Measured::new(
                mikui_layout::explicit_width_px(style).unwrap_or(width),
                padding.top + padding.bottom + menu.len() as f32 * (body.line_height_px + 8.0),
            );
        }
        if type_name == mikui_core::components::Spinner::TYPE_NAME {
            let size = mikui_core::components::Spinner::SIZE;
            return Measured::new(
                mikui_layout::explicit_width_px(style).unwrap_or(size),
                mikui_layout::explicit_height_px(style).unwrap_or(size),
            );
        }
        if type_name == "slider" {
            // #580/#598 review follow-up: every built-in container honors
            // an explicit `w-*`/`h-*` class by having `layout_container`
            // read `mikui_layout::explicit_width_px`/`explicit_height_px`
            // and let it win over whatever its own intrinsic/`avail_width`
            // default would be — a `Custom` leaf never got the same
            // treatment, since `mikui_layout`'s leaf-size arm takes this
            // function's returned `Measured` as final with no separate
            // override layered on top (`layout_container` is only used
            // for View/Card/Root/ScrollArea). Without this, `class("w-80")`
            // on a `Slider` silently did nothing: the renderer painted
            // (and hit-tested — `SliderRenderer` reads the real layout
            // size via `ctx.resolved_size`, not a second independent
            // derivation) whatever `props`/the hardcoded default below
            // resolved to, never the wider box the class asked for.
            let width = mikui_layout::explicit_width_px(style)
                .or_else(|| {
                    props
                        .get("width")
                        .and_then(|v| v.as_f64())
                        .map(|v| v as f32)
                })
                .unwrap_or(crate::components::SLIDER_WIDTH_PX);
            let height = mikui_layout::explicit_height_px(style)
                .or_else(|| {
                    props
                        .get("height")
                        .and_then(|v| v.as_f64())
                        .map(|v| v as f32)
                })
                .unwrap_or_else(|| self.theme.slider_height());
            return Measured::new(
                width.min(_max_width_px.unwrap_or(width)).max(0.0),
                height.max(0.0),
            );
        }
        if type_name == "toggle_button" {
            let size = crate::components::toggle_group::measure(
                props,
                self.text_system,
                self.text_faces().for_weight(FontWeight::Medium),
            );
            return Measured::new(size.width, size.height);
        }
        if type_name == "toggle" {
            // The renderer places the track and the label with the same
            // numbers (#580): an explicit `width` is the track's, and the
            // label is still reserved after it.
            let style = self.theme.toggle_sized(crate::bridge::switch_size(props));
            let size = crate::components::ToggleMetrics::new(
                props,
                &style,
                self.text_system,
                self.slug_font_id.unwrap_or(FontId::BITMAP),
            )
            .size();
            return Measured::new(size.width, size.height);
        }
        if matches!(type_name, "kbd" | "kbd_group") {
            let size = crate::components::kbd::layout(
                props,
                self.theme,
                self.text_system,
                self.text_faces().for_weight(FontWeight::Medium),
                |_, _, _, _, _| {},
            );
            return Measured::new(size.width, size.height);
        }
        if type_name == "badge" && props["nova"] == true {
            use crate::components::badge_nova as badge;
            let recipe = mikui_style::badge::badge();
            let details = badge::details(props);
            let label = props["label"].as_str().unwrap_or("badge");
            let measured = self.measure_sized_text(
                label,
                recipe.font_size as f32,
                recipe.line_height as f32,
                TextAlign::Start,
                None,
                FontWeight::Medium,
            );
            return Measured::new(
                (measured.size.width + badge::chrome_width(&details)).ceil(),
                recipe.height as f32,
            );
        }

        if type_name == "badge" {
            // #654: real-glyph-measured label width/height, against the
            // same `size`-resolved `WgpuTheme::badge_label_metrics`
            // padding/label-style `BadgeRenderer::render` paints with —
            // not a flat `(80, 22)` regardless of what `label` actually is
            // (the fixed box both wasted space around a short label and
            // overran a long one into the renderer's ellipsis-truncation
            // fallback). An explicit `width`/`height` prop still overrides,
            // same precedence as every other arm here.
            //
            // `.ceil()` on the box (never on `label_width` itself, which
            // this and `BadgeRenderer::render`'s own identical formula
            // must keep feeding the same real measurement into): adding
            // then subtracting `padding` loses a hair of float precision
            // either way — "Beta" measured 26.390001px but this formula,
            // without the `.ceil()`, once rounded the box itself down to
            // 26.39px, 0.000001px narrower than the label it holds, which
            // was enough for `slug_text::expand_slug_text`'s own exact `>`
            // overflow comparison to call it overflow and fall all the way
            // back to an un-expanded "…" bitmap primitive. `.ceil()`
            // guarantees the box is never narrower than what was actually
            // measured, in either direction this sum/difference could
            // round.
            let label = props
                .get("label")
                .and_then(|v| v.as_str())
                .unwrap_or("badge");
            let size =
                crate::bridge::builtins::badge_size(props.get("size").and_then(|v| v.as_str()));
            let (_corner_radius, padding, label_style) = self.theme.badge_label_metrics(size);
            let label_width = crate::components::measure_label_width(
                self.text_system,
                self.slug_font_id.unwrap_or(FontId::BITMAP),
                label_style.font_size_px,
                label_style.line_height_px,
                label,
            );
            let width = props
                .get("width")
                .and_then(|v| v.as_f64())
                .map(|v| v as f32)
                .unwrap_or((padding.left + label_width + padding.right).ceil());
            let height = props
                .get("height")
                .and_then(|v| v.as_f64())
                .map(|v| v as f32)
                .unwrap_or((label_style.line_height_px + padding.top + padding.bottom).ceil());
            return Measured::new(width, height);
        }
        if type_name == "breadcrumb" {
            let items: Vec<String> = props
                .get("items")
                .and_then(|v| serde_json::from_value(v.clone()).ok())
                .unwrap_or_default();
            let body_style = self.theme.body_style();
            let font = self.slug_font_id.unwrap_or(FontId::BITMAP);
            let separator_width = crate::components::measure_label_width(
                self.text_system,
                font,
                body_style.font_size_px,
                body_style.line_height_px,
                "/",
            ) + 16.0;
            let width: f32 = items
                .iter()
                .map(|item| {
                    crate::components::measure_label_width(
                        self.text_system,
                        font,
                        body_style.font_size_px,
                        body_style.line_height_px,
                        item,
                    )
                })
                .sum::<f32>()
                + separator_width * items.len().saturating_sub(1) as f32;
            let height = props
                .get("height")
                .and_then(|v| v.as_f64())
                .map(|v| v as f32)
                .unwrap_or(20.0);
            return Measured::new(width, height);
        }
        if type_name == "input_otp" {
            let length = props.get("length").and_then(|v| v.as_u64()).unwrap_or(6) as usize;
            let slot_size = props
                .get("slot_size")
                .and_then(|v| v.as_f64())
                .map(|v| v as f32)
                .unwrap_or(40.0);
            let width = length as f32 * slot_size
                + length.saturating_sub(1) as f32 * crate::components::INPUT_OTP_SLOT_GAP_PX;
            return Measured::new(width, slot_size);
        }
        if type_name == "command_query" {
            // Mirrors `measure_text_field`'s own content-driven width:
            // `CommandQueryRenderer::render` paints at the exact same
            // `WgpuTheme::input_for_viewport` chrome/font a real
            // `TextField` does (it's the same `InputStyle`/`
            // text_field_editable` call), so measuring against anything
            // else would reserve a box the paint pass then disagrees
            // with.
            let input_style = self.theme.input_for_viewport(false, self.viewport_width);
            let height = self.theme.tokens.spacing.input_height;
            let text_style = input_style.text_style;
            let query = props.get("query").and_then(|v| v.as_str()).unwrap_or("");
            let placeholder = props
                .get("placeholder")
                .and_then(|v| v.as_str())
                .unwrap_or("");
            let query_width = self
                .measure_sized_text(
                    query,
                    text_style.font_size_px,
                    text_style.line_height_px,
                    TextAlign::Start,
                    None,
                    crate::types::FontWeight::Regular,
                )
                .size
                .width;
            let placeholder_width = self
                .measure_sized_text(
                    placeholder,
                    text_style.font_size_px,
                    text_style.line_height_px,
                    TextAlign::Start,
                    None,
                    crate::types::FontWeight::Regular,
                )
                .size
                .width;
            let content_width = query_width.max(placeholder_width).max(160.0);
            return Measured::new(
                content_width + input_style.padding.left + input_style.padding.right,
                height,
            );
        }
        if type_name == mikui_core::components::context_menu::RICH_CONTEXT_TRIGGER {
            let width = props["width"].as_f64().unwrap_or(304.0) as f32;
            let height = props["height"].as_f64().unwrap_or(171.0) as f32;
            return Measured::new(width.min(_max_width_px.unwrap_or(width)), height);
        }
        if type_name == "disclosure_trigger" && props["composed"] == true {
            if let Some(button) = mikui_core::components::disclosure::button_presentation(props) {
                let mut measured = self.measure_button_node(&button, style, _max_width_px);
                measured.size.width =
                    mikui_layout::explicit_width_px(style).unwrap_or(measured.size.width);
                if props["full_width"] == true {
                    measured.size.width = _max_width_px.unwrap_or(measured.size.width);
                }
                return measured;
            }
        }
        if type_name == "disclosure_trigger" && props["accordion"] == true {
            use crate::components::accordion;
            let label = props["label"].as_str().unwrap_or("");
            let inline_space = accordion::inline_space(props);
            let text = self.measure_sized_text(
                label,
                accordion::FONT_SIZE,
                accordion::LINE_HEIGHT,
                TextAlign::Start,
                _max_width_px.map(|width| (width - inline_space).max(0.0)),
                FontWeight::Medium,
            );
            return Measured::new(
                _max_width_px.unwrap_or(text.size.width + inline_space),
                accordion::trigger_height(
                    props,
                    text.size.height,
                    self.theme.tokens.spacing.stroke_width_hairline,
                ),
            );
        }

        if type_name == "alert_dialog_trigger" && props["panel_size"].is_string() {
            let label = props["label"].as_str().unwrap_or("");
            let variant =
                serde_json::from_value(props["variant"].clone()).unwrap_or(ButtonVariant::Ghost);
            let button = mikui_runtime::ButtonProps {
                label: label.to_owned(),
                variant,
                on_press: None,
                disabled: props["disabled"] == true,
                details: Some(Box::new(mikui_runtime::ButtonDetails {
                    size: Some(mikui_runtime::ButtonSize::Default),
                    ..Default::default()
                })),
            };
            return self.measure_button_node(&button, style, _max_width_px);
        }

        if type_name == "context_menu_trigger"
            || type_name == "hover_card_trigger"
            || type_name == "alert_dialog_trigger"
            || type_name == "disclosure_trigger"
        {
            // `ContextMenuTriggerRenderer`/`HoverCardTriggerRenderer`/
            // `AlertDialogTriggerRenderer`/`DisclosureTriggerRenderer` all
            // paint this exactly like a `Ghost`-variant `Button` (see
            // their own doc) — reuse `measure_button` itself rather than a
            // second copy of its padding/min-width math that could drift
            // from it. `disclosure_trigger`'s own glyph prefix (`>`/`v`,
            // derived from `open` at render time, see that renderer's own
            // doc) is a fixed-width monospace-ish prefix already baked
            // into the label this measures below.
            let label = props.get("label").and_then(|v| v.as_str()).unwrap_or("");
            let label = if type_name == "disclosure_trigger" && props["preview"].is_object() {
                use mikui_core::components::disclosure;
                let label = disclosure::active_label(props);
                let width = self
                    .measure_sized_text(
                        label,
                        14.0,
                        20.0,
                        TextAlign::Start,
                        None,
                        FontWeight::Regular,
                    )
                    .size
                    .width
                    + 20.0;
                return Measured::new(_max_width_px.map_or(width, |limit| limit.min(width)), 24.0);
            } else if type_name == "disclosure_trigger" {
                let open = props.get("open").and_then(|v| v.as_bool()).unwrap_or(false);
                std::borrow::Cow::Owned(mikui_core::components::disclosure::disclosure_label(
                    label, open,
                ))
            } else {
                std::borrow::Cow::Borrowed(label)
            };
            return self.measure_button(&label, ButtonVariant::Ghost, style, _max_width_px);
        }

        if type_name == "separator" {
            // Only the thickness and an authored size are known here. The
            // layout gives the length, from the row or column.
            let vertical = props
                .get("orientation")
                .and_then(|v| v.as_str())
                .is_some_and(|s| s == "vertical");
            let (default_width, default_height) = if vertical { (1.0, 0.0) } else { (0.0, 1.0) };
            let width = mikui_layout::explicit_width_px(style)
                .or_else(|| {
                    props
                        .get("width")
                        .and_then(|v| v.as_f64())
                        .map(|v| v as f32)
                })
                .unwrap_or(default_width);
            let height = mikui_layout::explicit_height_px(style)
                .or_else(|| {
                    props
                        .get("height")
                        .and_then(|v| v.as_f64())
                        .map(|v| v as f32)
                })
                .unwrap_or(default_height);
            return Measured::new(width, height);
        }
        if type_name == "textarea" {
            // Review follow-up, same bug class the `"slider"` arm above
            // was fixed for: `explicit_width_px`/`explicit_height_px`
            // must win over `props`/the hardcoded default below, or a
            // `class("w-96")` on a `Textarea` silently does nothing —
            // the renderer paints/hit-tests via `ctx.resolved_size`
            // (`TextareaRenderer::render`'s own fix), but that size is
            // only ever as wide as what this function returns, since
            // `mikui_layout`'s leaf-size arm takes `Measured` as final
            // with no separate class override layered on top the way
            // `layout_container`-based nodes get.
            //
            // #581: `rows` reserves `rows * line_height` of text, plus
            // the same `InputStyle::padding` top/bottom
            // `components::textarea`'s own paint pass insets its text
            // rect by — `self.theme.input(true)` (not `(false)`) for
            // the same reason `caret_for_x`'s own doc gives: active
            // vs. idle only ever differ in color, never in the
            // padding/text_style geometry this measurement reads.
            let rows = props.get("rows").and_then(|v| v.as_u64()).unwrap_or(3) as f32;
            let textarea_style = self.theme.input(true);
            let line_height = textarea_style
                .text_style
                .line_height_px
                .max(textarea_style.text_style.font_size_px);
            let default_height =
                rows * line_height + textarea_style.padding.top + textarea_style.padding.bottom;
            let width = mikui_layout::explicit_width_px(style)
                .or_else(|| {
                    props
                        .get("width")
                        .and_then(|v| v.as_f64())
                        .map(|v| v as f32)
                })
                .unwrap_or(crate::components::TEXTAREA_WIDTH_PX);
            let height = mikui_layout::explicit_height_px(style)
                .or_else(|| {
                    props
                        .get("height")
                        .and_then(|v| v.as_f64())
                        .map(|v| v as f32)
                })
                .unwrap_or(default_height);
            return Measured::new(width, height);
        }
        if type_name == "select" {
            // Review follow-up, same bug class the `"slider"`/`"textarea"`
            // arms above were fixed for: `explicit_width_px` must win
            // over `props`/the hardcoded `SELECT_WIDTH_PX` default below,
            // or `class("w-96")` on a `Select` silently does nothing —
            // `SelectRenderer::render`'s own fix reads `ctx.resolved_size`
            // for its trigger/list width, but that size is only ever as
            // wide as what this function returns.
            //
            // #581: in-flow, not a popover — reserves the trigger's own
            // height plus one row per option *while open*, so
            // `mikui-layout` pushes later siblings down rather than the
            // list painting over them. See `crate::components::select`'s
            // own module doc for the #619/#271 coordination note this
            // choice avoids needing. Height is not part of this review's
            // class-sizing fix (a `Select`'s height is always intrinsic
            // to its trigger/open-row-count, never a caller-supplied
            // explicit size), so it stays `props`-then-default only,
            // unlike `width`.
            let list_height = if props["open"] == true {
                mikui_core::components::select::visible_rows(props).count() as f32
                    * crate::components::SELECT_OPTION_ROW_HEIGHT_PX
            } else {
                0.0
            };
            let default_height = crate::components::select::trigger_height(props) + list_height;
            let width = mikui_layout::explicit_width_px(style)
                .or_else(|| {
                    props
                        .get("width")
                        .and_then(|v| v.as_f64())
                        .map(|v| v as f32)
                })
                .unwrap_or(crate::components::SELECT_WIDTH_PX);
            let height = props
                .get("height")
                .and_then(|v| v.as_f64())
                .map(|v| v as f32)
                .unwrap_or(default_height);
            return Measured::new(width, height);
        }
        if type_name == "radio_group" {
            // Review follow-up, same bug class the `"slider"`/
            // `"textarea"`/`"select"` arms above were fixed for:
            // `explicit_width_px`/`explicit_height_px` must win over
            // `props`/the hardcoded defaults below, or a `class("w-96")`/
            // `class("h-36")` on a `RadioGroup` silently does nothing —
            // `RadioGroupRenderer::render`'s own fix reads
            // `ctx.resolved_size`, but that size is only ever as wide/
            // tall as what this function returns. An explicit height
            // reaching `components::radio_group`'s own row-geometry fix
            // this way (not just an explicit `height` *prop*, which
            // already worked before this arm existed) is what makes
            // painting and `crate::pointer::row_index_at`'s hit-testing
            // agree for a `class`-driven height too.
            let option_count = props
                .get("options")
                .and_then(|v| v.as_array())
                .map(|a| a.len())
                .unwrap_or(0);
            let default_height = option_count as f32 * crate::components::RADIO_GROUP_ROW_HEIGHT_PX;
            let width = mikui_layout::explicit_width_px(style)
                .or_else(|| {
                    props
                        .get("width")
                        .and_then(|v| v.as_f64())
                        .map(|v| v as f32)
                })
                .unwrap_or(crate::components::RADIO_GROUP_WIDTH_PX);
            let height = mikui_layout::explicit_height_px(style)
                .or_else(|| {
                    props
                        .get("height")
                        .and_then(|v| v.as_f64())
                        .map(|v| v as f32)
                })
                .unwrap_or(default_height);
            return Measured::new(width, height);
        }
        if type_name == "checkbox" {
            // Review follow-up (round 3), same bug class the `"slider"`/
            // `"textarea"`/`"select"`/`"radio_group"` arms above were
            // fixed for: `explicit_width_px`/`explicit_height_px` must
            // win over `props`/the hardcoded 18×18 default below, or a
            // `class("w-12 h-12")` on a `Checkbox` silently does nothing
            // — `CheckboxRenderer::render`'s own fix reads
            // `ctx.resolved_size`, but that size is only ever as wide/
            // tall as what this function returns.
            let default_side = if props["nova"] == true { 16.0 } else { 18.0 };
            let width = mikui_layout::explicit_width_px(style)
                .or_else(|| {
                    props
                        .get("width")
                        .and_then(|v| v.as_f64())
                        .map(|v| v as f32)
                })
                .unwrap_or(default_side);
            let height = mikui_layout::explicit_height_px(style)
                .or_else(|| {
                    props
                        .get("height")
                        .and_then(|v| v.as_f64())
                        .map(|v| v as f32)
                })
                .unwrap_or(default_side);
            return Measured::new(width, height);
        }
        if type_name == "tabs" {
            // Review follow-up (round 3), same bug class as `"checkbox"`
            // above: `TabsRenderer` reuses `segmented_select`'s own paint
            // pass and default sizing (see that renderer's own doc for
            // the equal-width-segment simplification this mirrors), but
            // a `class("w-*"/"h-*")` on a `Tabs` silently did nothing
            // until `TabsRenderer::render`'s own matching fix below.
            let tab_count = props
                .get("labels")
                .and_then(|v| v.as_array())
                .map(|a| a.len())
                .unwrap_or(0);
            let default_width =
                tab_count.max(1) as f32 * crate::components::SEGMENTED_SELECT_SEGMENT_WIDTH_PX;
            let width = mikui_layout::explicit_width_px(style)
                .or_else(|| {
                    props
                        .get("width")
                        .and_then(|v| v.as_f64())
                        .map(|v| v as f32)
                })
                .unwrap_or(default_width);
            let height = mikui_layout::explicit_height_px(style)
                .or_else(|| {
                    props
                        .get("height")
                        .and_then(|v| v.as_f64())
                        .map(|v| v as f32)
                })
                .unwrap_or(crate::components::SEGMENTED_SELECT_HEIGHT_PX);
            return Measured::new(width, height);
        }
        if type_name == "skeleton" {
            // A placeholder has no content, only authored sizes. The
            // properties are inline styles in the DOM, so they beat classes.
            let prop = |name: &str| props.get(name).and_then(|v| v.as_f64()).map(|v| v as f32);
            let width = prop("width")
                .or_else(|| mikui_layout::explicit_width_px(style))
                .unwrap_or(100.0);
            let height = prop("height")
                .or_else(|| mikui_layout::explicit_height_px(style))
                .unwrap_or(16.0);
            return Measured::new(width, height);
        }
        let (default_width, default_height) = match type_name {
            "badge" => (80.0, 22.0),
            "alert" => (320.0, 60.0),
            "segmented_select" => {
                let option_count = props
                    .get("options")
                    .and_then(|v| v.as_array())
                    .map(|a| a.len())
                    .unwrap_or(0);
                (
                    option_count.max(1) as f32
                        * crate::components::SEGMENTED_SELECT_SEGMENT_WIDTH_PX,
                    crate::components::SEGMENTED_SELECT_HEIGHT_PX,
                )
            }
            _ => return Measured::default(),
        };
        let width = props
            .get("width")
            .and_then(|v| v.as_f64())
            .map(|v| v as f32)
            .unwrap_or(default_width);
        let height = props
            .get("height")
            .and_then(|v| v.as_f64())
            .map(|v| v as f32)
            .unwrap_or(default_height);
        Measured::new(width, height)
    }

    /// Delegates to `custom_is_overlay` — the same tooltip-always /
    /// badge-opt-in rule the pre-#287 walker's `is_flow_excluded` enforced
    /// by hand in `walk_children`. `mikui_layout` now owns dropping an
    /// overlay node (and its descendants) from flow entirely.
    fn is_overlay(&self, type_name: &str, props: &serde_json::Value) -> bool {
        custom_is_overlay(type_name, props)
    }

    /// #513 review round 9: the same hairline every `ScrollArea`'s own
    /// painted border uses (`scroll_area_container().stroke_width`, which
    /// `ScrollAreaViewport` itself already reads via
    /// `tokens.spacing.stroke_width_hairline` — see that struct's own doc
    /// comment) — so `mikui-layout` sizes/positions a `ScrollArea`'s
    /// children against the exact same border-inset space
    /// `render_scroll_area`'s content clip cuts to, with no separate
    /// post-hoc shift needed to reconcile the two.
    fn scroll_area_inset(&self) -> f32 {
        self.theme.scroll_area_container().stroke_width
    }
}

// Keep the public WgpuLeafMeasure usable with its existing struct literals.
struct RegisteredLayoutMeasure<'a> {
    #[cfg(native_shell)]
    owns_menubars: bool,
    leaf: &'a WgpuLeafMeasure<'a>,
    registry: &'a WgpuRendererRegistry,
    labels: Option<&'a PreparedLabels<'a>>,
}

impl LeafMeasure for RegisteredLayoutMeasure<'_> {
    fn balanced_wrap_width(
        &self,
        tree: &AppTree,
        id: NodeId,
        text: &mikui_runtime::TextProps,
        style: &ResolvedStyle,
        width_px: f32,
    ) -> Option<f32> {
        // A prepared label is one line.
        if self.labels.is_some_and(|labels| labels.contains_key(&id)) {
            return None;
        }
        self.leaf
            .balanced_wrap_width(tree, id, text, style, width_px)
    }

    fn measure_text(
        &self,
        content: &str,
        variant: TextVariant,
        style: &ResolvedStyle,
        max_width_px: Option<f32>,
    ) -> Measured {
        self.leaf
            .measure_text(content, variant, style, max_width_px)
    }

    fn measure_text_leaf(
        &self,
        tree: &AppTree,
        id: NodeId,
        text: &mikui_runtime::TextProps,
        style: &ResolvedStyle,
        max_width_px: Option<f32>,
    ) -> Measured {
        if let Some(text) = tree.presentation::<mikui_style::element::PreformattedText>(id) {
            let metrics = preformatted::viewport(text, max_width_px);
            return Measured::new(metrics.width, metrics.height);
        }
        let mut measured = if self.labels.is_some_and(|labels| labels.contains_key(&id)) {
            self.measure_text_node(id, text, style, max_width_px)
        } else {
            self.leaf
                .measure_text_leaf(tree, id, text, style, max_width_px)
        };
        // The text backend derives the paint line budget from the inner height.
        // Leave intrinsic width and the full semantic text unchanged.
        if let Some(lines) = tree.presentation::<mikui_style::element::LineClamp>(id) {
            let font = text_font_size_px(text.variant, style);
            let line = resolved_line_height_px(font, style, tree.presentation::<Paragraph>(id));
            let (top, bottom) =
                text_border_insets_px(style, self.leaf.theme.tokens.spacing.stroke_width_hairline);
            measured.size.height = measured
                .size
                .height
                .min(line * f32::from(lines.0.get()) + top + bottom);
        }
        measured
    }

    fn measure_text_node(
        &self,
        id: NodeId,
        text: &mikui_runtime::TextProps,
        style: &ResolvedStyle,
        max_width_px: Option<f32>,
    ) -> Measured {
        if let Some(label) = self.labels.and_then(|labels| labels.get(&id)) {
            // Keep the ordinary offered width. Intrinsic width and line
            // height come from the same prepared run used by paint.
            return Measured::new(
                max_width_px.unwrap_or(label.measured.logical_width_px),
                label.measured.block_height_px,
            );
        }
        self.leaf.measure_text_node(id, text, style, max_width_px)
    }

    fn measure_rich_text(
        &self,
        text: &mikui_runtime::rich_text::RichText,
        variant: TextVariant,
        style: &ResolvedStyle,
        max_width_px: Option<f32>,
    ) -> Measured {
        self.leaf
            .measure_rich_text(text, variant, style, max_width_px)
    }

    fn measure_rich_text_leaf(
        &self,
        tree: &AppTree,
        id: NodeId,
        text: &mikui_runtime::rich_text::RichText,
        variant: TextVariant,
        style: &ResolvedStyle,
        max_width_px: Option<f32>,
    ) -> Measured {
        self.leaf
            .measure_rich_text_leaf(tree, id, text, variant, style, max_width_px)
    }

    fn min_content_rich_text_width(
        &self,
        text: &mikui_runtime::rich_text::RichText,
        variant: TextVariant,
        style: &ResolvedStyle,
    ) -> f32 {
        self.leaf.min_content_rich_text_width(text, variant, style)
    }

    fn measure_button(
        &self,
        label: &str,
        variant: ButtonVariant,
        style: &ResolvedStyle,
        max_width_px: Option<f32>,
    ) -> Measured {
        self.leaf
            .measure_button(label, variant, style, max_width_px)
    }

    fn measure_button_node(
        &self,
        button: &mikui_runtime::ButtonProps,
        style: &ResolvedStyle,
        max_width_px: Option<f32>,
    ) -> Measured {
        self.leaf.measure_button_node(button, style, max_width_px)
    }

    fn text_field_min_width(
        &self,
        field: &mikui_runtime::TextFieldProps,
        style: &ResolvedStyle,
    ) -> Option<f32> {
        self.leaf.text_field_min_width(field, style)
    }

    fn measure_text_field(
        &self,
        value: &str,
        placeholder: &str,
        style: &ResolvedStyle,
        max_width_px: Option<f32>,
    ) -> Measured {
        self.leaf
            .measure_text_field(value, placeholder, style, max_width_px)
    }

    fn measure_custom_leaf(
        &self,
        tree: &AppTree,
        id: NodeId,
        type_name: &str,
        props: &serde_json::Value,
        style: &ResolvedStyle,
        max_width_px: Option<f32>,
    ) -> Measured {
        if tree
            .presentation::<mikui_style::element::LabelBox>(id)
            .is_some()
        {
            return self
                .leaf
                .measure_custom_leaf(tree, id, type_name, props, style, max_width_px);
        }
        self.measure_custom(type_name, props, style, max_width_px)
    }

    fn measure_custom(
        &self,
        type_name: &str,
        props: &serde_json::Value,
        style: &ResolvedStyle,
        max_width_px: Option<f32>,
    ) -> Measured {
        #[cfg(native_shell)]
        if self.owns_menubars && type_name == mikui_core::components::menubar::TYPE_NAME {
            let model = mikui_core::components::menubar::model(props);
            let size = menubar::Metrics {
                theme: self.leaf.theme,
                text_system: self.leaf.text_system,
                font: self.leaf.slug_font_id.unwrap_or(FontId::BITMAP),
            }
            .bar_size(&model);
            let width = mikui_layout::explicit_width_px(style)
                .unwrap_or(size.width)
                .min(max_width_px.unwrap_or(f32::INFINITY));
            return Measured::new(
                width,
                mikui_layout::explicit_height_px(style).unwrap_or(size.height),
            );
        }
        self.leaf
            .measure_custom(type_name, props, style, max_width_px)
    }

    fn measure_text_content_height(
        &self,
        tree: &AppTree,
        node: &mikui_runtime::Node,
        viewport_width: f32,
        _width: f32,
    ) -> Option<f32> {
        let NodeKind::Custom { props, .. } = &node.kind else {
            return None;
        };
        let style = input_group::area_style(
            tree,
            node,
            self.leaf.theme,
            viewport_width,
            self.leaf.theme.input(false),
        );
        let leading = style
            .text_style
            .line_height_px
            .max(style.text_style.font_size_px);
        let value = props["value"]
            .as_str()
            .filter(|value| !value.is_empty())
            .or_else(|| props["placeholder"].as_str())
            .unwrap_or_default();
        // The retained editor paints and positions its caret on logical lines.
        let lines = value.split('\n').count() as f32;
        Some(lines * leading + style.padding.top + style.padding.bottom)
    }

    fn is_overlay(&self, type_name: &str, props: &serde_json::Value) -> bool {
        self.leaf.is_overlay(type_name, props)
    }

    fn scroll_area_inset(&self) -> f32 {
        self.leaf.scroll_area_inset()
    }

    fn custom_container_insets(&self, node: &mikui_runtime::Node) -> Option<mikui_layout::Insets> {
        let NodeKind::Custom { type_name, props } = &node.kind else {
            return None;
        };
        if type_name == crate::sidebar::PANEL {
            return Some(mikui_layout::Insets::default());
        }
        let insets = self
            .registry
            .renderer_for(type_name)?
            .container_insets(node, props)?;
        Some(mikui_layout::Insets {
            left: insets.left,
            top: insets.top,
            right: insets.right,
            bottom: insets.bottom,
        })
    }
}

/// Whether a `Custom` node type floats over the flow entirely rather than
/// participating in it — see [`WgpuLeafMeasure::is_overlay`]'s docs.
/// `Tooltip` floats unconditionally — there is no non-overlay tooltip.
/// `Badge` floats only when its `overlay` prop is `true`; the default
/// (`false`, or the prop absent) keeps ordinary flow behavior.
fn custom_is_overlay(type_name: &str, props: &serde_json::Value) -> bool {
    match type_name {
        crate::sidebar::PANEL => crate::sidebar::is_mobile(type_name, props),
        "tooltip"
        | mikui_core::components::popover::TYPE_NAME
        | mikui_core::components::ToastViewport::TYPE_NAME => true,
        "badge" => props
            .get("overlay")
            .and_then(|v| v.as_bool())
            .unwrap_or(false),
        _ => false,
    }
}

/// Converts a backend-neutral [`mikui_layout::Rect`] into this crate's own
/// [`crate::types::Rect`] — the exact conversion
/// `crates/graphics/tests/mikui_layout_interop.rs` proved compatible for
/// issue #63, now the walker's real per-node lookup (#287).
fn layout_rect_to_wgpu(r: mikui_layout::Rect) -> Rect {
    Rect::new(
        Point::new(r.origin.x, r.origin.y),
        Size::new(r.size.width, r.size.height),
    )
}

/// `layout.get(id)`, converted to this crate's [`crate::types::Rect`].
/// `None` for a hidden node or a dropped overlay subtree — see
/// [`mikui_layout::LayoutResult::get`].
fn node_rect(layout: &mikui_layout::LayoutResult, id: NodeId) -> Option<Rect> {
    layout.get(id).map(layout_rect_to_wgpu)
}

/// An expanded Select paints its options inside a single layout box. Both
/// panel translation and scroll ancestors must reveal the same active row.
pub(crate) fn select_highlight_rect(tree: &AppTree, id: NodeId, rect: Rect) -> Option<Rect> {
    let NodeKind::Custom { type_name, props } = &tree.get(id)?.kind else {
        return None;
    };
    if type_name != "select" || !props.get("open")?.as_bool()? {
        return None;
    }
    // A windowed popup always keeps its highlight visible. Reveal the
    // trigger in enclosing scroll areas without scrolling an imaginary list.
    if tree
        .presentation::<mikui_style::element::ChoiceField>(id)
        .is_some()
    {
        return Some(rect);
    }
    in_flow_highlight_rect(props, rect)
}

fn in_flow_highlight_rect(props: &serde_json::Value, mut rect: Rect) -> Option<Rect> {
    let highlight = props
        .get("highlighted")
        .and_then(|v| v.as_u64())
        .or_else(|| props.get("selected")?.as_u64())
        .unwrap_or_default() as usize;
    // Group headings occupy a full row each, so locate the painted row
    // rather than using the option index directly.
    let row = mikui_core::components::select::visible_rows(props).position(|row| {
        matches!(row, mikui_core::components::select::Row::Option { index, .. } if index == highlight)
    })?;
    rect.size.height = crate::components::SELECT_OPTION_ROW_HEIGHT_PX;
    rect.origin.y += crate::components::select::trigger_height(props)
        + row as f32 * crate::components::SELECT_OPTION_ROW_HEIGHT_PX;
    Some(rect)
}

/// Walk `tree` from the root and return a fresh [`WalkOutput`] (scene,
/// hit-tests, per-node layouts).
///
/// Eager rebuild: callers invoke this fresh per frame once
/// `AppTree::is_dirty()` returns true (or on first paint). The function
/// does not look at `is_dirty` itself; the caller owns the gate. This is
/// the stateless reference implementation — no cache, always a full walk.
/// [`walk_app_tree_cached`] is the incremental sibling.
///
/// `Result<_, MikuiError>` is plumbed through so future extension
/// renderers that surface real errors can flow them up the stack;
/// v0.6.0 never returns `Err`.
pub fn walk_app_tree(
    tree: &AppTree,
    registry: &WgpuRendererRegistry,
    options: &WalkOptions<'_>,
) -> Result<WalkOutput, MikuiError> {
    walk_app_tree_inner(WalkTree::Read(tree), registry, options, None, false, None)
        .map(|(output, _stats)| output)
}

/// Owned geometry and host focus from a single render walk.
///
/// `layout` is the exact post-scroll layout used to paint this walk, before
/// render transforms and clipping. It is not screen/DPI-correct geometry.
/// `focused_node` is the caller's current focus supplied in `WalkOptions`,
/// excluding nodes retired during windowed layout. The host must keep this
/// paired with the same tree/window and fence retained requests when
/// publishing another generation.
#[derive(Debug)]
pub struct WalkSnapshot {
    pub layout: mikui_layout::LayoutResult,
    pub focused_node: Option<NodeId>,
    /// Frozen, bounded render-space geometry from this same layout and walk.
    pub frames: frames::FrameSnapshot,
}

/// Opt-in snapshot sibling of [`walk_app_tree`]. Moves out the existing
/// post-layout result; performs no second layout pass and adds no adapter.
/// Consume it with the same `tree` before allowing tree/focus mutations.
pub fn walk_app_tree_with_snapshot(
    tree: &AppTree,
    registry: &WgpuRendererRegistry,
    options: &WalkOptions<'_>,
) -> Result<(WalkOutput, WalkSnapshot), MikuiError> {
    let mut snapshot = None;
    let (output, _) = walk_app_tree_inner_with_snapshot(
        WalkTree::Read(tree),
        registry,
        options,
        None,
        false,
        WalkPaint::default(),
        Some(&mut snapshot),
        None,
    )?;
    Ok((
        output,
        snapshot.expect("successful walk captures its layout"),
    ))
}

/// Incremental sibling of [`walk_app_tree`] (#229): same output, but a
/// built-in (`View`/`Text`/`Button`) subtree whose
/// [`AppTree::subtree_revision`] hasn't moved since `cache` last captured
/// it — at the exact same layout position — is spliced from the cached
/// primitives/hit-entries/layouts instead of being re-walked. See the
/// module docs' "Per-subtree dirty tracking" section for the cacheability
/// rules. Returns the fresh [`WalkOutput`] plus a [`WalkStats`] the caller
/// can use to confirm the cache is actually doing something (e.g. in a
/// test, or future profiling).
///
/// `cache` is keyed by `NodeId` and persists across calls — the caller
/// (`WgpuApp`) owns one for the life of the app and passes it every frame.
/// A theme, viewport, or font registry change flushes it wholesale.
/// Text systems that return no [`FontRegistryRevision`] bypass this cache.
pub fn walk_app_tree_cached(
    tree: &AppTree,
    registry: &WgpuRendererRegistry,
    options: &WalkOptions<'_>,
    cache: &mut WalkCache,
) -> Result<(WalkOutput, WalkStats), MikuiError> {
    walk_app_tree_cached_with_capabilities(tree, registry, options, cache, false)
}

pub(crate) fn walk_app_tree_cached_with_capabilities(
    tree: &AppTree,
    registry: &WgpuRendererRegistry,
    options: &WalkOptions<'_>,
    cache: &mut WalkCache,
    supports_disabled_layers: bool,
) -> Result<(WalkOutput, WalkStats), MikuiError> {
    walk_app_tree_cached_with_preedit(
        tree,
        registry,
        options,
        cache,
        supports_disabled_layers,
        None,
    )
}

pub(crate) fn walk_app_tree_cached_with_preedit(
    tree: &AppTree,
    registry: &WgpuRendererRegistry,
    options: &WalkOptions<'_>,
    cache: &mut WalkCache,
    supports_disabled_layers: bool,
    preedit: Option<PreeditPaint<'_>>,
) -> Result<(WalkOutput, WalkStats), MikuiError> {
    walk_app_tree_inner(
        WalkTree::Read(tree),
        registry,
        options,
        Some(cache),
        supports_disabled_layers,
        preedit,
    )
}

/// Walk and reconcile lazy collections against the current scroll viewports.
/// When the tree is retained in a `RefCell`, use
/// [`mikui_runtime::tree::Retired::with_borrow`] and pass the scoped tree
/// so discarded row handlers can re-enter the owner after the walk.
pub fn walk_app_tree_windowed(
    tree: &mut AppTree,
    registry: &WgpuRendererRegistry,
    options: &WalkOptions<'_>,
    cache: Option<&mut WalkCache>,
) -> Result<(WalkOutput, WalkStats), MikuiError> {
    walk_app_tree_windowed_with_capabilities(tree, registry, options, cache, false)
}

/// Retained walk for embedded hosts whose visible region is smaller than the
/// drawing surface.
pub fn walk_app_tree_windowed_in_viewport(
    tree: &mut AppTree,
    registry: &WgpuRendererRegistry,
    options: &WalkOptions<'_>,
    visible: Rect,
) -> Result<(WalkOutput, WalkStats), MikuiError> {
    walk_app_tree_windowed_with_overlays(tree, registry, options, visible, None, None)
}

/// The same embedded walk with the host's retained popover stack.
pub fn walk_app_tree_windowed_with_overlays(
    tree: &mut AppTree,
    registry: &WgpuRendererRegistry,
    options: &WalkOptions<'_>,
    visible: Rect,
    popovers: Option<&mikui_core::components::popover::Popovers>,
    dismissed_tooltip: Option<NodeId>,
) -> Result<(WalkOutput, WalkStats), MikuiError> {
    walk_app_tree_windowed_with_presentation(
        tree,
        registry,
        options,
        visible,
        popovers,
        dismissed_tooltip,
        None,
    )
}

/// [`walk_app_tree_windowed_with_presentation`] for a host that leaves the
/// focus ring off a focus that came from a pointer:
/// `options.focused_node` is then only the node to ring, and `focus` the
/// focused node, which layout and the returned snapshot follow. `modal` is the
/// viewport dialogs are centred in, where it differs from `visible`.
#[doc(hidden)]
#[allow(clippy::too_many_arguments)]
pub fn walk_app_tree_windowed_with_focus(
    tree: &mut AppTree,
    registry: &WgpuRendererRegistry,
    options: &WalkOptions<'_>,
    focus: Option<NodeId>,
    visible: Rect,
    modal: Option<Rect>,
    scrim_in_alpha: bool,
    popovers: Option<&mikui_core::components::popover::Popovers>,
    dismissed_tooltip: Option<NodeId>,
    text_offsets: Option<&HashMap<NodeId, [f32; 2]>>,
    composing: Option<Composing>,
) -> Result<(WalkOutput, WalkStats), MikuiError> {
    walk_app_tree_windowed_with_snapshot(
        tree,
        registry,
        options,
        None,
        false,
        WalkPaint {
            text_offsets,
            composing,
            modal_viewport: Some(modal.unwrap_or(visible)),
            anchor_viewport: Some(visible),
            popovers,
            dismissed_tooltip,
            logical_focus: Some(focus),
            scrim_in_alpha,
            ..WalkPaint::default()
        },
        None,
    )
}

/// Walk an embedded viewport with its current Text element scroll offsets.
pub fn walk_app_tree_windowed_with_presentation(
    tree: &mut AppTree,
    registry: &WgpuRendererRegistry,
    options: &WalkOptions<'_>,
    visible: Rect,
    popovers: Option<&mikui_core::components::popover::Popovers>,
    dismissed_tooltip: Option<NodeId>,
    text_offsets: Option<&HashMap<NodeId, [f32; 2]>>,
) -> Result<(WalkOutput, WalkStats), MikuiError> {
    walk_app_tree_windowed_with_snapshot(
        tree,
        registry,
        options,
        None,
        false,
        WalkPaint {
            text_offsets,
            modal_viewport: Some(visible),
            popovers,
            dismissed_tooltip,
            ..WalkPaint::default()
        },
        None,
    )
}

/// A live native renderer can isolate all disabled button chrome. Public
/// walks use the blend-space-specific fallback in `render_button`.
pub(crate) fn walk_app_tree_windowed_with_capabilities(
    tree: &mut AppTree,
    registry: &WgpuRendererRegistry,
    options: &WalkOptions<'_>,
    cache: Option<&mut WalkCache>,
    supports_disabled_layers: bool,
) -> Result<(WalkOutput, WalkStats), MikuiError> {
    walk_app_tree_windowed_with_preedit(
        tree,
        registry,
        options,
        cache,
        supports_disabled_layers,
        None,
    )
}

pub(crate) fn walk_app_tree_windowed_with_preedit(
    tree: &mut AppTree,
    registry: &WgpuRendererRegistry,
    options: &WalkOptions<'_>,
    cache: Option<&mut WalkCache>,
    supports_disabled_layers: bool,
    preedit: Option<PreeditPaint<'_>>,
) -> Result<(WalkOutput, WalkStats), MikuiError> {
    walk_app_tree_windowed_with_snapshot(
        tree,
        registry,
        options,
        cache,
        supports_disabled_layers,
        WalkPaint {
            text_offsets: None,
            popovers: None,
            modal_viewport: None,
            dismissed_tooltip: None,
            preedit,
            composing: None,
            logical_focus: None,
            scrim_in_alpha: false,
            anchor_viewport: None,
            selection: None,
            #[cfg(native_shell)]
            menubars: None,
        },
        None,
    )
}

/// Same owner walk, including collection reconciliation and cached replay.
pub(crate) fn walk_app_tree_windowed_with_snapshot(
    tree: &mut AppTree,
    registry: &WgpuRendererRegistry,
    options: &WalkOptions<'_>,
    cache: Option<&mut WalkCache>,
    supports_disabled_layers: bool,
    paint: WalkPaint<'_>,
    snapshot: Option<&mut Option<WalkSnapshot>>,
) -> Result<(WalkOutput, WalkStats), MikuiError> {
    walk_app_tree_inner_with_snapshot(
        WalkTree::Write(tree),
        registry,
        options,
        cache,
        supports_disabled_layers,
        paint,
        snapshot,
        None,
    )
}

#[cfg_attr(not(native_shell), allow(dead_code))]
pub(crate) fn is_tab_stop(tree: &AppTree, node: &mikui_runtime::Node) -> bool {
    // A preview trigger is one with or without a handler: focus opens it.
    is_keyboard_focusable(node)
        || matches!(&node.kind, NodeKind::Button(button) if !button.disabled)
            && mikui_core::components::overlay::hover_anchor(tree, node.id)
}

pub(crate) fn is_keyboard_focusable(node: &mikui_runtime::Node) -> bool {
    match &node.kind {
        NodeKind::Button(button) => {
            !button.disabled
                && button.on_press.is_some()
                && mikui_core::components::calendar::is_tab_stop(node)
        }
        NodeKind::TextField(field) => !field.disabled,
        NodeKind::ScrollArea(_) => !node.children.is_empty(),
        NodeKind::Custom { type_name, props }
            if type_name == mikui_core::components::menubar::TYPE_NAME =>
        {
            cfg!(native_shell)
                && mikui_core::components::menubar::model(props)
                    .active_menu()
                    .is_some()
        }
        NodeKind::Custom { type_name, props } => is_keyboard_focusable_custom(type_name, props),
        _ => false,
    }
}

pub(crate) fn is_keyboard_focusable_custom(type_name: &str, props: &serde_json::Value) -> bool {
    if type_name == "chart" || type_name == crate::components::navigation_menu::retained::CONTROL {
        return props["a11y"]["focusable"] == true;
    }
    #[cfg(native_shell)]
    if type_name == crate::components::resizable::retained::TYPE_NAME {
        return true;
    }
    if type_name == "slider" {
        return props.is_object() && props["disabled"] != true;
    }
    if type_name == "menu_list" {
        return mikui_core::components::menu_list::model(props)
            .selected_index()
            .is_some();
    }
    if type_name == "disclosure_trigger" && props["accordion"] == true {
        return true;
    }
    !props
        .get("disabled")
        .and_then(|value| value.as_bool())
        .unwrap_or(false)
        && matches!(
            type_name,
            "toggle"
                | "toggle_button"
                | "checkbox"
                | "radio_group"
                | "select"
                | "tabs"
                | "textarea"
                | "input_otp"
                | "command_query"
                | "context_menu_trigger"
                | mikui_core::components::context_menu::RICH_CONTEXT_TRIGGER
                | "hover_card_trigger"
                | "alert_dialog_trigger"
                | "disclosure_trigger"
        )
}

enum WindowedFocusStop {
    Mounted(NodeId),
    Gap(NodeId, std::ops::Range<usize>),
}

fn stops(
    tree: &AppTree,
    id: NodeId,
    mounted: &std::collections::HashSet<NodeId>,
    out: &mut Vec<WindowedFocusStop>,
) {
    if mounted.contains(&id) {
        out.push(WindowedFocusStop::Mounted(id));
    }
    let Some(node) = tree.get(id) else { return };
    let spec = tree.windowed_rows(id).filter(|_| mounted.contains(&id));
    let rows = tree.mounted_windowed_rows(id);
    if let (Some(_), Some(&(first, _))) = (spec, rows.first()) {
        out.push(WindowedFocusStop::Gap(id, 0..first));
    }
    for &child in &node.children {
        stops(tree, child, mounted, out);
    }
    if let (Some(spec), Some(&(last, _))) = (spec, rows.last()) {
        out.push(WindowedFocusStop::Gap(id, last + 1..spec.count));
    }
}

fn row_has_stop(
    tree: &AppTree,
    id: NodeId,
    width: f32,
    pending_stop: &impl Fn(&mikui_runtime::Node) -> bool,
) -> bool {
    let Some(node) = tree.get(id) else {
        return false;
    };
    if tree.is_node_hidden_at(node, width)
        || matches!(&node.kind, NodeKind::Custom { type_name, props } if custom_is_overlay(type_name, props))
    {
        return false;
    }
    is_tab_stop(tree, node)
        || pending_stop(node)
        || tree.windowed_rows(id).is_some_and(|spec| spec.count > 0)
        || node
            .children
            .iter()
            .any(|&child| row_has_stop(tree, child, width, pending_stop))
}

/// A collection row that precedes the next mounted focus stop.
#[doc(hidden)]
pub struct WindowedTabTarget {
    pub area: NodeId,
    pub index: usize,
    pub offset: f32,
}

impl WindowedTabTarget {
    /// Resolve the directional focus stop inside the row after layout.
    pub fn focus(&self, tree: &AppTree, order: &[NodeId], reverse: bool) -> Option<NodeId> {
        if self.index >= tree.windowed_rows(self.area)?.count {
            return None;
        }
        let row = tree
            .mounted_windowed_rows(self.area)
            .iter()
            .find_map(|&(index, id)| (index == self.index).then_some(id))?;
        let mut candidates = order.iter().copied().filter(|&id| {
            let mut cursor = Some(id);
            while let Some(node) = cursor {
                if node == row {
                    return true;
                }
                cursor = tree.get(node).and_then(|node| node.parent);
            }
            false
        });
        if reverse {
            candidates.next_back()
        } else {
            candidates.next()
        }
    }
}

/// A directional search interval between the original mounted focus stops.
#[doc(hidden)]
pub struct WindowedTabGap {
    pub area: NodeId,
    range: std::ops::Range<usize>,
    reverse: bool,
}

impl WindowedTabGap {
    /// Owned hosts can search directly. Retained hosts release the owner
    /// after every temporary row, including a failed construction.
    pub fn next(&mut self, tree: &mut AppTree, width: f32) -> Option<WindowedTabTarget> {
        loop {
            if let std::ops::ControlFlow::Break(target) = self.probe(tree, width, |_| false) {
                return target;
            }
        }
    }

    /// Release each temporary row after the enclosing renderer borrow.
    #[doc(hidden)]
    pub fn next_retained<T>(
        &mut self,
        owner: &std::cell::RefCell<T>,
        width: f32,
        tree: impl Fn(&mut T) -> &mut AppTree,
    ) -> Option<WindowedTabTarget> {
        loop {
            let step = mikui_runtime::tree::Retired::with_borrow(owner, |core, retired| {
                self.probe(&mut retired.scope(tree(core)), width, |_| false)
            });
            if let std::ops::ControlFlow::Break(target) = step {
                return target;
            }
        }
    }

    pub(crate) fn probe(
        &mut self,
        tree: &mut AppTree,
        width: f32,
        pending_stop: impl Fn(&mikui_runtime::Node) -> bool,
    ) -> std::ops::ControlFlow<Option<WindowedTabTarget>> {
        tree.probe_windowed_focus_row(self.area, &mut self.range, self.reverse, |tree, row| {
            row_has_stop(tree, row, width, &pending_stop)
        })
        .map_break(|index| {
            let index = index?;
            let spec = tree.windowed_rows(self.area)?;
            let (_, padding) = mikui_layout::leaf_padding_px(&tree.get(self.area)?.resolved);
            Some(WindowedTabTarget {
                area: self.area,
                index,
                offset: spec.row_top(index) as f32 + padding,
            })
        })
    }
}

/// Collect the logical gaps before the next mounted control in Tab order.
#[doc(hidden)]
pub fn windowed_tab_gaps(
    tree: &AppTree,
    order: &[NodeId],
    current: Option<NodeId>,
    reverse: bool,
    wrap: bool,
) -> Vec<WindowedTabGap> {
    if !tree.has_windowed_rows()
        || !mikui_core::components::alert_dialog::open_trigger_ids(tree).is_empty()
    {
        return Vec::new();
    }
    let mut entries = Vec::new();
    stops(
        tree,
        tree.root(),
        &order.iter().copied().collect(),
        &mut entries,
    );
    if reverse {
        entries.reverse();
    }
    let start = current
        .and_then(|current| {
            entries
                .iter()
                .position(|stop| matches!(stop, WindowedFocusStop::Mounted(id) if *id == current))
        })
        .map_or(0, |position| position + 1);
    let wrapped = if wrap { &entries[..start] } else { &[] };
    entries[start..]
        .iter()
        .chain(wrapped)
        .map_while(|stop| match stop {
            WindowedFocusStop::Mounted(_) => None,
            WindowedFocusStop::Gap(area, range) => Some(WindowedTabGap {
                area: *area,
                range: range.clone(),
                reverse,
            }),
        })
        .filter(|gap| !gap.range.is_empty())
        .collect()
}

enum WalkTree<'a> {
    Read(&'a AppTree),
    Write(&'a mut AppTree),
}

impl WalkTree<'_> {
    fn tree(&self) -> &AppTree {
        match self {
            Self::Read(tree) => tree,
            Self::Write(tree) => tree,
        }
    }
}

/// Apply each live `ScrollArea`'s scroll offset (#328) to its descendants'
/// already-computed rects, so painting, per-node layouts, and hit-testing
/// all agree on the scrolled position with no separate offset bookkeeping
/// downstream — see [`mikui_layout::LayoutResult::translate`]'s doc
/// comment. Runs for the normal flow and separately for each positioned
/// fixed subtree, before
/// any painting.
///
/// Returns the *clamped* offset actually applied per `ScrollArea` id —
/// `[0, content_len - viewport_len]`, computed here against the
/// *untranslated* rects this same `compute_layout` call just produced.
/// `render_scroll_area` reads this (via [`WgpuRenderCtx::scroll_offsets`])
/// instead of the raw host-stored intent, so it never needs to re-derive
/// the clamp itself — translating a descendant's rect loses the
/// information needed to recompute content length from it directly (the
/// shift itself *is* the offset), so the clamped value has to travel
/// forward from here, not be recomputed downstream.
/// Returns `(clamped_offsets, content_lens)` — every `ScrollArea` in the
/// tree gets an entry in both maps, not just the ones `scroll_offsets`
/// (the host's live, possibly-empty input) happens to mention, so a
/// never-yet-scrolled `ScrollArea` still reports its real content length
/// on first paint (`raw_offset` defaults to `0.0` for one with no entry).
///
/// `border_width` (#513 review round 8, revised round 9) is the
/// container's own border stroke width, used here only to size the scroll
/// *limit* against the border-inset viewport height/top rather than the
/// outer box's. The actual child placement is no longer this function's
/// job (round 8's repro): `mikui-layout`'s `LeafMeasure::scroll_area_inset`
/// hook (round 9) folds `border_width` into a `ScrollArea`'s own padding,
/// so `compute_layout` itself already places every descendant at the
/// border-inset origin, on both axes — not the outer box's top-left —
/// before this function ever runs. All this loop still does is undo the
/// *scroll* amount (`-clamped`, vertical only — there is no horizontal
/// scrolling) on top of that already-correct resting position, and size
/// `max_offset` so offset `0.0` aligns content's top with the clip's top
/// and `max_offset` aligns content's bottom with the clip's bottom —
/// exactly the CSS padding-box convention the clip itself already
/// assumes.
fn apply_scroll_offsets(
    tree: &AppTree,
    layout: &mut mikui_layout::LayoutResult,
    nodes: impl Iterator<Item = NodeId>,
    scroll_offsets: &HashMap<NodeId, f32>,
    border_width: f32,
    corner_radius: f32,
) -> (
    HashMap<NodeId, f32>,
    HashMap<NodeId, f32>,
    HashMap<NodeId, ScrollAreaViewport>,
) {
    // As layout does, an unbordered scroll area adds no pixel.
    let border_of = |id| {
        let unbordered = tree
            .presentation::<mikui_runtime::view_geometry::Unbordered>(id)
            .is_some();
        if unbordered {
            0.0
        } else {
            border_width
        }
    };
    // #341 round 2: a nested `ScrollArea`'s descendants are also part of
    // its ancestor `ScrollArea`'s own subtree, so computing one
    // `ScrollArea`'s clamp *and* applying its `translate` before moving on
    // to the next (the original single-pass loop, iterating a `HashMap` in
    // nondeterministic order) let one ScrollArea's shift land on rects
    // another ScrollArea's own content-length measurement then read —
    // silently under- or over-counting that content by the first one's
    // offset depending on which happened to run first. Every clamp (and,
    // #341 round 3, every `content_len`) is computed here from the
    // untranslated layout this same `compute_layout` call just produced,
    // before any `translate` call runs, so no ScrollArea's measurement can
    // ever see another's shift — regardless of `HashMap` iteration order,
    // and regardless of how many `ScrollArea`s sit between it and the
    // rect being measured. `render_scroll_area` (#341 round 3) reads
    // `content_lens` back out through `WgpuRenderCtx::scroll_content_lens`
    // instead of re-deriving it from already-translated rects, which could
    // only undo *its own* shift and not an inner nested `ScrollArea`'s.
    let mut clamped_offsets = HashMap::with_capacity(scroll_offsets.len());
    let mut content_lens = HashMap::with_capacity(scroll_offsets.len());
    let mut pending_shifts: Vec<(Vec<NodeId>, mikui_layout::Point)> =
        Vec::with_capacity(scroll_offsets.len());
    for node in nodes.filter_map(|node| tree.get(node)) {
        if conversation::is_attachment_group(node) {
            let Some(rect) = node_rect(layout, node.id) else {
                continue;
            };
            let rtl = layout.is_rtl(node.id);
            let extent = node
                .children
                .iter()
                .filter_map(|&id| node_rect(layout, id))
                .map(|child| {
                    if rtl {
                        rect.width_end() - child.origin.x
                    } else {
                        child.width_end() - rect.origin.x
                    }
                })
                .fold(rect.size.width, f32::max);
            let offset = scroll_offsets
                .get(&node.id)
                .copied()
                .unwrap_or(0.0)
                .clamp(0.0, (extent - rect.size.width).max(0.0));
            clamped_offsets.insert(node.id, offset);
            content_lens.insert(node.id, extent);
            if offset != 0.0 {
                let x = if rtl { offset } else { -offset };
                pending_shifts.push((
                    subtree_node_ids(tree, node.id, false),
                    mikui_layout::Point::new(x, 0.0),
                ));
            }
            continue;
        }
        if !matches!(node.kind, NodeKind::ScrollArea(_)) {
            continue;
        }
        let scroll_id = node.id;
        let raw_offset = scroll_offsets.get(&scroll_id).copied().unwrap_or(0.0);
        let Some(own_rect) = node_rect(layout, scroll_id) else {
            continue;
        };
        // `corner_radius` doesn't matter to this particular measurement
        // (only `.rect`'s height is read, to size the scroll limit) —
        // `0.0` is passed here. This loop still can't be the walk's *one*
        // `ScrollAreaViewport` computation, though: a nested `ScrollArea`'s
        // `own_rect` here is read from the *untranslated* layout
        // (deliberately, so one `ScrollArea`'s shift can never contaminate
        // another's measurement — see this function's own top-of-body
        // comment), so its `.rect.origin` at this point doesn't yet
        // reflect any ancestor's shift. The real, final-position cache
        // (`viewports`, below) is built in a second pass, after
        // `pending_shifts` has been applied — see its own comment.
        let viewport = ScrollAreaViewport::new(own_rect, 0.0, border_of(scroll_id));
        let viewport_height = viewport.rect.size.height;
        // #513 review round 9: `mikui-layout` now folds the border into a
        // `ScrollArea`'s own padding (`LeafMeasure::scroll_area_inset`), so
        // `compute_layout` already placed every descendant at the
        // border-inset viewport's own top (`viewport.rect.origin.y`), not
        // the outer box's (`own_rect.origin.y`) — measuring against the
        // latter here would double-count the border as part of the
        // content instead of the viewport.
        let viewport_top = viewport.rect.origin.y;
        // #341: the real content extent can be deeper than the immediate
        // children — e.g. a `View.h-16` direct child whose own box is
        // clamped to 64px but whose *own* children (text lines) overflow
        // past that, per this crate's own overflow-not-overlap contract
        // (#328's flex-shrink fix). Measuring only `node.children` would
        // report that 64px as the whole content length and conclude
        // there's nothing to scroll to, even though real content extends
        // further. Walk the whole subtree instead.
        let descendant_ids = subtree_node_ids(tree, scroll_id, false);
        let content_len =
            if let Some(extent) = mikui_layout::windowed_content_height(tree, scroll_id) {
                extent.max(viewport_height)
            } else {
                // A nested collection's rows live in its own scroll space.
                let extent_ids = if tree.has_windowed_rows() {
                    subtree_node_ids(tree, scroll_id, true)
                } else {
                    Vec::new()
                };
                let ids = if tree.has_windowed_rows() {
                    &extent_ids
                } else {
                    &descendant_ids
                };
                ids.iter()
                    .filter_map(|&id| node_rect(layout, id))
                    .map(|rect| rect.height_end() - viewport_top)
                    .fold(viewport_height, f32::max)
            };
        content_lens.insert(scroll_id, content_len);
        let max_offset = (content_len - viewport_height).max(0.0);
        let clamped = raw_offset.clamp(0.0, max_offset);
        clamped_offsets.insert(scroll_id, clamped);
        // #513 review round 9: children already rest at the border-inset
        // viewport's origin (both axes) straight out of `compute_layout` —
        // see `LeafMeasure::scroll_area_inset`'s doc comment — so only the
        // live scroll amount itself needs undoing here, on the vertical
        // axis only (there is no horizontal scrolling).
        pending_shifts.push((descendant_ids, mikui_layout::Point::new(0.0, -clamped)));
    }
    for (descendant_ids, shift) in pending_shifts {
        for descendant_id in descendant_ids {
            layout.translate(descendant_id, shift);
        }
    }
    // #513 review round 8: this is the *one* computation of each
    // `ScrollArea`'s real, border-inset viewport geometry for this entire
    // walk — published through `WalkOutput`/`WgpuRenderCtx::scroll_viewports`
    // so every other consumer (`render_scroll_area`'s own content clip,
    // divider-clearance, scrollbar track/thumb, and focus-ring radius; a
    // host's own drag/keyboard-paging/scroll-into-view logic in app.rs)
    // reads the exact same struct instead of separately re-deriving it (with
    // its own, possibly-mismatched corner radius or border width) at its own
    // call site — the bug pattern that recurred at a new call site every
    // round from 3 through 8. Deliberately a *second* pass, run only now
    // that every `pending_shifts` translate above has already landed: unlike
    // `content_lens`'s measurement (which must read the untranslated layout
    // so one `ScrollArea`'s shift can never contaminate another's own
    // measurement), a nested `ScrollArea`'s own *position* genuinely isn't
    // final until every enclosing ancestor's shift has been applied to it —
    // reading `node_rect` here, after the loop above, gives the exact same
    // rect `render_scroll_area` and `self.scroll_areas` (app.rs) go on to
    // see for it.
    let mut viewports = HashMap::with_capacity(clamped_offsets.len());
    for &scroll_id in clamped_offsets.keys() {
        if !tree
            .get(scroll_id)
            .is_some_and(|node| matches!(node.kind, NodeKind::ScrollArea(_)))
        {
            continue;
        }
        if let Some(final_rect) = node_rect(layout, scroll_id) {
            viewports.insert(
                scroll_id,
                ScrollAreaViewport::new(final_rect, corner_radius, border_of(scroll_id)),
            );
        }
    }
    (clamped_offsets, content_lens, viewports)
}

/// The highest edge any node's rect reaches in `layouts`, excluding a
/// `ScrollArea`'s own descendants (#374 review round 5). `mikui-layout`'s
/// column layout never clips a child to its own parent's box — only an
/// explicit `ScrollArea` does — so every other rect in `layouts` already
/// reports its real, unclamped position even if the viewport handed to
/// `compute_layout` was shorter than the tree's full natural content; the
/// bottommost edge across those is exactly a host's natural content
/// height, with no second "measure at a huge height" layout pass needed.
/// A `ScrollArea`'s own descendants are excluded because that box clips
/// and scrolls them independently — their full unclamped extent (e.g.
/// every row of a long list, not just the ones that fit in its own
/// bounded box) must never inflate this measurement, confirmed
/// empirically against [`crate::components::scroll_area`]'s own kind of
/// fixture (see `mikui_web::canvas::CanvasApp::rebuild_and_render`, this
/// function's own first caller, for why: it reads this exact signal to
/// decide whether to grow a host-owned `<canvas>` element to fit its
/// content, and without this exclusion grew it to fit every row of a
/// bounded, independently-scrollable list unclipped).
pub fn natural_content_height(tree: &AppTree, layouts: &[NodeLayout]) -> f32 {
    layouts
        .iter()
        .filter(|l| !has_scroll_area_ancestor(tree, l.node) && !is_in_floating_panel(tree, l.node))
        .map(|l| l.rect.height_end())
        .fold(0.0_f32, f32::max)
}

fn is_in_floating_panel(tree: &AppTree, id: NodeId) -> bool {
    let mut node = tree.get(id);
    while let Some(current) = node {
        if tree
            .presentation::<mikui_runtime::view_geometry::OutOfFlow>(current.id)
            .is_some()
            || current
                .class
                .raw()
                .split_whitespace()
                .any(|token| token == "alert-dialog-panel")
        {
            return true;
        }
        node = current.parent.and_then(|id| tree.get(id));
    }
    false
}

/// True when any strict ancestor of `id` (not `id` itself) is a
/// `ScrollArea`.
fn has_scroll_area_ancestor(tree: &AppTree, id: NodeId) -> bool {
    let mut current = tree.get(id).and_then(|n| n.parent);
    while let Some(parent_id) = current {
        if tree
            .get(parent_id)
            .is_some_and(|n| matches!(n.kind, NodeKind::ScrollArea(_)))
        {
            return true;
        }
        current = tree.get(parent_id).and_then(|n| n.parent);
    }
    false
}

/// Every id in `id`'s subtree, not including `id` itself — used to shift
/// a whole scrolled region's rects in one pass (#328).
fn subtree_node_ids(tree: &AppTree, id: NodeId, stop_at_windows: bool) -> Vec<NodeId> {
    let mut out = Vec::new();
    let mut stack: Vec<NodeId> = tree.get(id).map(|n| n.children.clone()).unwrap_or_default();
    while let Some(next_id) = stack.pop() {
        if tree
            .presentation::<mikui_runtime::view_geometry::OutOfFlow>(next_id)
            .is_some()
        {
            continue;
        }
        out.push(next_id);
        if stop_at_windows && tree.windowed_rows(next_id).is_some() {
            continue;
        }
        if let Some(node) = tree.get(next_id) {
            stack.extend(node.children.iter().copied());
        }
    }
    out
}

/// Prepared runs have intrinsic coordinates. Align their complete line,
/// excluding the measurement tolerance, for both the ink guard and paint.
pub(crate) fn label_start_offset(width: f32, advance: f32) -> f32 {
    (width - mikui_layout::WIDTH_RECOVERY_EPSILON_PX - advance).max(0.0)
}

pub(crate) struct PreparedLabel<'a> {
    pub measured: &'a mikui_text::TextLayout,
    /// The layout `measured` comes from, which knows the source clusters.
    #[cfg(feature = "opentype-shaping")]
    pub layout: &'a mikui_text::shaping::opentype::BidiLayout,
    pub paint_runs: &'a [mikui_text::LayoutRun],
}

pub(crate) type PreparedLabels<'a> = HashMap<NodeId, PreparedLabel<'a>>;

// Only the checked retained-label projections supply this state. Default
// walks, caches, snapshot ingress and all editable nodes always pass None.
#[cfg(feature = "opentype-shaping")]
pub(crate) fn walk_prepared_labels(
    tree: &AppTree,
    registry: &WgpuRendererRegistry,
    options: &WalkOptions<'_>,
    labels: &PreparedLabels<'_>,
    selection: Option<&mut selection::TextSelectionFrame>,
) -> Result<(WalkOutput, WalkSnapshot), MikuiError> {
    let mut snapshot = None;
    let (output, _) = walk_app_tree_inner_with_snapshot(
        WalkTree::Read(tree),
        registry,
        options,
        None,
        false,
        WalkPaint {
            selection,
            ..WalkPaint::default()
        },
        Some(&mut snapshot),
        Some(labels),
    )?;
    Ok((
        output,
        snapshot.expect("successful label walk captures layout"),
    ))
}

fn alert_dialog_panel(tree: &AppTree) -> Option<(NodeId, &mikui_runtime::Node)> {
    mikui_core::components::alert_dialog::open_trigger_ids(tree)
        .into_iter()
        .find_map(|trigger| {
            let wrapper = tree.get(tree.get(trigger)?.parent?)?;
            let panel = tree.get(*wrapper.children.get(1)?)?;
            panel
                .class
                .raw()
                .split_whitespace()
                .any(|token| token == "alert-dialog-panel")
                .then_some((trigger, panel))
        })
}

fn paint_alert_dialog_link(
    ctx: &mut WgpuRenderCtx<'_>,
    trigger: NodeId,
    panel: &mikui_runtime::Node,
    layout: &mut mikui_layout::LayoutResult,
    layouts: &mut Vec<NodeLayout>,
) {
    let Some(NodeKind::Custom { props, .. }) = ctx.tree.get(trigger).map(|node| &node.kind) else {
        return;
    };
    let Some(before) = props["description_link"]["before"].as_str() else {
        return;
    };
    let Some(label) = props["description_link"]["label"].as_str() else {
        return;
    };
    let Some(link) = mikui_core::components::alert_dialog::description_link_id(ctx.tree, trigger)
    else {
        return;
    };
    let Some(description) = panel.children.get(1).and_then(|id| ctx.tree.get(*id)) else {
        return;
    };
    let NodeKind::Text(text) = &description.kind else {
        return;
    };
    let Some(rect) = node_rect(layout, description.id) else {
        return;
    };
    let Some(width) = layout.text_content_width_px(description.id) else {
        return;
    };
    // The same lines and alignment as the painted description.
    let align = text_leaf_align(layout, description);
    let (offset, width) = wrap_box(layout, description.id, align, width);
    let font_size = text_font_size_px(text.variant, &description.resolved);
    let line_height = resolved_line_height_px(
        font_size,
        &description.resolved,
        ctx.tree.presentation::<Paragraph>(description.id),
    );
    let spec = LayoutSpec {
        // A description's weight is the regular one.
        font_id: ctx.slug_font_id.unwrap_or(FontId::BITMAP),
        font_size_px: font_size,
        line_height_px: line_height,
        align: map_align(align),
        max_lines: Some(line_budget(rect.size.height, line_height)),
        ..LayoutSpec::default()
    };
    let (pad_x, _) = mikui_layout::leaf_padding_px(&description.resolved);
    let start = before.chars().count() as u32;
    let range = start..start + label.chars().count() as u32;
    // A line holds a run for each face, and bidi order can split one link.
    struct LinkLine {
        baseline: f32,
        /// The top of the underline.
        under: f32,
        ascent: f32,
        /// Left and right edge of each of the link's glyphs.
        extents: Vec<(f32, f32)>,
    }
    let mut lines: Vec<LinkLine> = Vec::new();
    let runs = ctx.text_system.layout(&text.content, &spec, Some(width));
    let origin = Point::new(rect.origin.x + pad_x + offset, rect.origin.y);
    #[cfg(feature = "slug")]
    let painted = {
        let outlines = crate::slug_text::draws_outlines(&runs, width, ctx.text_system);
        crate::components::underline::painted(
            ctx.scene,
            runs.iter().filter(|_| outlines).map(|run| (run, origin)),
            &[ctx.slug_font_id],
            ctx.text_system,
            ctx.registry.device_pixel_ratio,
        )
    };
    for run in runs {
        let under = origin.y + run.line_y_baseline_px + 2.0;
        #[cfg(feature = "slug")]
        let under = painted
            .underline_top(origin, &run, mikui_style::element::Underline::offset(2.0))
            .unwrap_or(under);
        // In right-to-left text the glyphs' order is not their clusters'.
        let mut extents = run
            .glyphs
            .iter()
            .filter(|glyph| range.contains(&glyph.cluster))
            .map(|glyph| {
                let left = run.origin_x_px + glyph.x_px;
                (left, left + glyph.x_advance_px)
            })
            .peekable();
        if extents.peek().is_none() {
            continue;
        }
        match lines
            .iter_mut()
            .find(|line| line.baseline == run.line_y_baseline_px)
        {
            Some(line) => {
                line.ascent = line.ascent.max(run.line_ascent_px);
                line.extents.extend(extents);
            }
            None => lines.push(LinkLine {
                baseline: run.line_y_baseline_px,
                under,
                ascent: run.line_ascent_px,
                extents: extents.collect(),
            }),
        }
    }
    let mut link_rect: Option<Rect> = None;
    for LinkLine {
        baseline,
        under,
        ascent,
        mut extents,
    } in lines
    {
        // One underline for each stretch of glyphs that touch.
        extents.sort_by(|a, b| a.0.total_cmp(&b.0));
        extents.dedup_by(|next, kept| {
            let touches = next.0 <= kept.1 + 0.01;
            if touches {
                kept.1 = kept.1.max(next.1);
            }
            touches
        });
        let baseline = rect.origin.y + baseline;
        for (left, right) in extents {
            let x = origin.x + left;
            let line = Rect::new(
                Point::new(x, baseline - ascent),
                Size::new(right - left, line_height),
            );
            ctx.scene.quad(Quad {
                rect: Rect::new(Point::new(x, under), Size::new(line.size.width, 1.0)),
                fill: ctx.theme.tokens.muted_foreground,
                corner_radii: CornerRadii::all(0.0),
                stroke: None,
            });
            link_rect = Some(link_rect.map_or(line, |link_rect| link_rect.union(line)));
        }
    }
    let Some(rect) = link_rect else { return };
    if ctx.focused_node == Some(link) {
        let color = crate::components::halo_color(
            ctx.theme
                .tokens
                .primary_ring
                .multiply_alpha(FOCUS_RING_HALO_ALPHA),
            ctx.current_background,
            ctx.blend_space,
        );
        emit_link_outline(ctx.scene, rect, color);
    }
    layout.insert_leaf_children(
        panel.id,
        [(
            link,
            mikui_layout::Rect::new(
                mikui_layout::Point::new(rect.origin.x, rect.origin.y),
                mikui_layout::Size::new(rect.size.width, rect.size.height),
            ),
        )],
    );
    layouts.push(NodeLayout { node: link, rect });
    ctx.hits.push(HitTestEntry {
        node: link,
        rect,
        action: None,
        disabled: false,
        corner_radii: CornerRadii::all(0.0),
        clip_rect: None,
        rounded_clip: None,
        value_rect: None,
        transform: None,
    });
}

fn paint_alert_dialog(
    ctx: &mut WgpuRenderCtx<'_>,
    rect: Rect,
    footer: Option<f32>,
    scrim: mikui_style::element::Scrim,
    frame: mikui_style::modal::ModalFrame,
    scrim_in_alpha: bool,
) {
    let theme = ctx.theme;
    let radius = frame.panel.radius;
    let page = Rect::new(Point::new(0.0, 0.0), ctx.scene.viewport);
    let backdrop = ctx.current_background;
    fixed_layers::emit_scrim(ctx.scene, page, scrim, backdrop, ctx.blend_space);
    // What the ring is mixed over.
    let dimmed = crate::theme::srgb_over(Color::rgba(0.0, 0.0, 0.0, scrim.alpha), backdrop);
    // A modal panel is a floating surface, as the fixed layers paint theirs.
    let (background, foreground) = theme.tokens.popover_colors.unwrap_or_else(|| {
        (
            theme.tokens.card_fill.with_alpha(1.0),
            seed_ambient_foreground(theme),
        )
    });
    let ring = frame.panel.ring;
    let fill = ctx.current_foreground.with_alpha(ring.ring_alpha);
    let fill = if scrim_in_alpha && ctx.blend_space == BlendSpace::Linear {
        fill.with_alpha(alpha_over_lowered_alpha(fill, backdrop, scrim.alpha))
    } else {
        crate::theme::css_neutral_fill(fill, dimmed, ctx.blend_space)
    };
    // The ring is outside the panel, which has no border of its own.
    ctx.scene.quad(Quad {
        rect: rect.expand(ring.ring_width),
        fill,
        corner_radii: CornerRadii::all(radius + ring.ring_width),
        stroke: None,
    });
    ctx.scene.quad(Quad {
        rect,
        fill: background,
        corner_radii: CornerRadii::all(radius),
        stroke: None,
    });
    if let Some(footer) = footer {
        let footer_rect = Rect::new(
            Point::new(rect.origin.x, footer),
            Size::new(rect.size.width, (rect.height_end() - footer).max(0.0)),
        );
        let muted = theme.tokens.muted.multiply_alpha(frame.footer_fill_alpha);
        // As CSS mixes them over the panel.
        let fill = crate::theme::css_neutral_fill(muted, background, ctx.blend_space);
        let stroke = crate::theme::stroke_for_blend_space(
            theme.tokens.border,
            muted,
            background,
            ctx.blend_space,
        );
        ctx.scene.quad(Quad {
            rect: footer_rect,
            fill,
            corner_radii: CornerRadii {
                top_left: 0.0,
                top_right: 0.0,
                bottom_left: radius,
                bottom_right: radius,
            },
            stroke: None,
        });
        ctx.scene.quad(Quad {
            rect: Rect::new(
                footer_rect.origin,
                Size::new(footer_rect.size.width, frame.footer_border),
            ),
            fill: stroke,
            corner_radii: CornerRadii::all(0.0),
            stroke: None,
        });
    }
    ctx.current_background = background;
    ctx.current_foreground = foreground;
}

/// The linear-blend alpha of `fill` for a target that holds a dimmed page as
/// premultiplied linear colour under a lowered alpha, and is shown as
/// `encode(colour / alpha) * alpha`: the alpha that shows what CSS mixes,
/// `fill` over `page` under a black scrim of `scrim`.
fn alpha_over_lowered_alpha(fill: Color, page: Color, scrim: f32) -> f32 {
    let decode = |v: f32| {
        if v <= 0.040_45 {
            v / 12.92
        } else {
            ((v + 0.055) / 1.055).powf(2.4)
        }
    };
    let encode = |v: f32| {
        if v <= 0.003_130_8 {
            v * 12.92
        } else {
            1.055 * v.powf(1.0 / 2.4) - 0.055
        }
    };
    let luma = |c: Color| 0.2126 * c.r + 0.7152 * c.g + 0.0722 * c.b;
    let (top, under) = (luma(fill), luma(page) * (1.0 - scrim));
    let target = top * fill.a + under * (1.0 - fill.a);
    let shown = |a: f32| {
        let alpha = a + (1.0 - a) * (1.0 - scrim);
        let colour = a * decode(top) + (1.0 - a) * decode(luma(page)) * (1.0 - scrim);
        encode((colour / alpha).min(1.0)) * alpha
    };
    // `shown` is monotonic in the alpha, towards `top`.
    let rising = shown(1.0) > shown(0.0);
    let (mut low, mut high) = (0.0_f32, 1.0_f32);
    for _ in 0..20 {
        let middle = (low + high) * 0.5;
        if (shown(middle) < target) == rising {
            low = middle;
        } else {
            high = middle;
        }
    }
    (low + high) * 0.5
}

struct WalkLayout<'a> {
    text_offsets: Option<&'a HashMap<NodeId, [f32; 2]>>,
    geometry: &'a mikui_layout::LayoutResult,
    text_measure: &'a WgpuLeafMeasure<'a>,
    labels: Option<&'a PreparedLabels<'a>>,
    selection: Option<&'a selection::TextSelectionFrame>,
}

impl<'a> WgpuLeafMeasure<'a> {
    pub(crate) fn for_walk(options: &'a WalkOptions<'_>) -> Self {
        Self {
            theme: &options.theme,
            text_system: options.text_system,
            slug_font_id: options.slug_font_id,
            slug_font_id_bold: options.slug_font_id_bold,
            slug_font_id_medium: options.slug_font_id_medium,
            viewport_width: options.viewport.width,
        }
    }
}

/// Move paint and pointer targets together after natural measurement
/// and scroll extents have been resolved. Ancestor offsets compose.
fn apply_paint_offsets(
    tree: &AppTree,
    layout: &mut mikui_layout::LayoutResult,
    viewports: &mut HashMap<NodeId, crate::components::ScrollAreaViewport>,
    raised: &mut std::collections::HashSet<NodeId>,
) {
    for node in tree.nodes() {
        if tree
            .presentation::<mikui_style::element::Raised>(node.id)
            .is_some_and(|r| r.0)
        {
            let mut cursor = Some(node.id);
            while let Some(id) = cursor {
                if !raised.insert(id) {
                    break;
                }
                cursor = tree.get(id).and_then(|n| n.parent);
            }
        }
        let Some(motion) = tree.presentation::<mikui_style::element::PaintMotion>(node.id) else {
            continue;
        };
        if (motion.x == 0. && motion.y == 0.) || layout.get(node.id).is_none() {
            continue;
        }
        let shift = mikui_layout::Point::new(motion.x, motion.y);
        let descendants = subtree_node_ids(tree, node.id, false);
        for id in std::iter::once(node.id).chain(descendants) {
            layout.translate(id, shift);
            // Scroll clips and pointer bounds were resolved together with
            // scroll extents. Only move clips owned by the moving subtree.
            if let Some(viewport) = viewports.get_mut(&id) {
                viewport.rect.origin.x += shift.x;
                viewport.rect.origin.y += shift.y;
            }
        }
    }
}

fn walk_app_tree_inner(
    source: WalkTree<'_>,
    registry: &WgpuRendererRegistry,
    options: &WalkOptions<'_>,
    cache: Option<&mut WalkCache>,
    supports_disabled_layers: bool,
    preedit: Option<PreeditPaint<'_>>,
) -> Result<(WalkOutput, WalkStats), MikuiError> {
    walk_app_tree_inner_with_snapshot(
        source,
        registry,
        options,
        cache,
        supports_disabled_layers,
        WalkPaint {
            text_offsets: None,
            popovers: None,
            modal_viewport: None,
            dismissed_tooltip: None,
            preedit,
            composing: None,
            logical_focus: None,
            scrim_in_alpha: false,
            anchor_viewport: None,
            selection: None,
            #[cfg(native_shell)]
            menubars: None,
        },
        None,
        None,
    )
}

#[cfg(all(
    test,
    feature = "opentype-shaping",
    feature = "slug",
    not(target_arch = "wasm32")
))]
std::thread_local! {
    pub(crate) static RETAINED_LABEL_WALKS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

#[cfg(test)]
std::thread_local! {
    /// The counts of this thread's latest walk.
    pub(crate) static LAST_WALK: std::cell::Cell<WalkStats> = const {
        std::cell::Cell::new(WalkStats { walked: 0, reused: 0 })
    };
}

#[allow(clippy::too_many_arguments)] // Private per-walk prepared geometry; public options stay compatible.
fn walk_app_tree_inner_with_snapshot(
    source: WalkTree<'_>,
    registry: &WgpuRendererRegistry,
    options: &WalkOptions<'_>,
    mut cache: Option<&mut WalkCache>,
    supports_disabled_layers: bool,
    WalkPaint {
        text_offsets,
        popovers,
        modal_viewport,
        dismissed_tooltip,
        preedit,
        composing,
        logical_focus,
        scrim_in_alpha,
        anchor_viewport,
        mut selection,
        #[cfg(native_shell)]
        menubars,
    }: WalkPaint<'_>,
    snapshot: Option<&mut Option<WalkSnapshot>>,
    labels: Option<&PreparedLabels<'_>>,
) -> Result<(WalkOutput, WalkStats), MikuiError> {
    #[cfg(all(
        test,
        feature = "opentype-shaping",
        feature = "slug",
        not(target_arch = "wasm32")
    ))]
    RETAINED_LABEL_WALKS.set(RETAINED_LABEL_WALKS.get() + 1);
    registry.painted_tooltips.borrow_mut().clear();
    let mut scene = Scene::new(options.viewport);
    let mut hit_tests: Vec<HitTestEntry> = Vec::new();
    let mut layouts: Vec<NodeLayout> = Vec::new();
    let logical_focus = logical_focus.unwrap_or(options.focused_node);
    let mut stats = WalkTraversal {
        preedit,
        logical_focus,
        #[cfg(native_shell)]
        menubars,
        #[cfg(test)]
        probe_separator: cache
            .as_ref()
            .is_some_and(|cache| cache.custom_probe.is_some())
            && registry.probe_has_builtin_separator(),
        marks: frames::PaintMarks::new(cache.as_deref_mut().map_or(snapshot.is_some(), |cache| {
            cache.publishes |= snapshot.is_some();
            cache.publishes
        })),
        ..WalkTraversal::default()
    };

    // The real layout pass (#287): one upfront `mikui_layout::compute_layout`
    // call over the whole tree, before any painting — see the module docs'
    // "Layout model" section. `render_view`/`render_text`/`render_button`
    // below each just look up their own already-computed rect.
    let measure = WgpuLeafMeasure::for_walk(options);
    let viewport = mikui_layout::Size::new(options.viewport.width, options.viewport.height);
    let registered_measure = RegisteredLayoutMeasure {
        #[cfg(native_shell)]
        owns_menubars: menubars.is_some(),
        leaf: &measure,
        registry,
        labels,
    };
    let mut focused_node = options.focused_node;
    let painted_cards;
    let visible = modal_viewport.unwrap_or(Rect::new(Point::new(0.0, 0.0), options.viewport));
    let mut source = source;
    let (mut layout_result, sidebar_overlay) = match &mut source {
        WalkTree::Read(tree) => (
            mikui_layout::compute_layout(tree, viewport, &registered_measure),
            None,
        ),
        WalkTree::Write(tree) => {
            let overlay = crate::sidebar::overlay(tree, viewport);
            let layout = mikui_layout::flex::compute_windowed_layout_with_overlay(
                tree,
                viewport,
                &registered_measure,
                options.scroll_offsets,
                overlay,
            )
            .map_err(|error| MikuiError::Rendering(error.to_string()))?;
            (layout, overlay)
        }
    };
    let tree = source.tree();
    focused_node = focused_node.filter(|&id| tree.get(id).is_some());
    let mut logical_focus = logical_focus.filter(|&id| tree.get(id).is_some());
    let generic_dialog = alert_dialog_panel(tree).and_then(|(trigger, panel)| {
        if !mikui_core::components::dialog::is_dialog(tree, trigger) {
            return None;
        }
        in_reach(visible, anchor_viewport, |visible| {
            layout_result.insert_dialog(
                tree,
                &registered_measure,
                viewport.width,
                panel.id,
                visible,
            )
        })
        .map(|(rect, footer)| (trigger, rect, footer))
    });
    crate::components::navigation_menu::retained::place_controls(
        tree,
        &mut layout_result,
        logical_focus,
        options.viewport.width,
    );
    // A host's input finds fixed panels in the visible viewport, not in the
    // one a dialog is centred in.
    let layer_viewport = anchor_viewport.unwrap_or(visible);
    let mut layers = fixed_layers::open(tree, layer_viewport, |panel, width| {
        Some(mikui_layout::measure_fixed_height(
            tree,
            &registered_measure,
            options.viewport.width,
            panel,
            width,
        ))
    });
    let hairline = options.theme.tokens.spacing.stroke_width_hairline;
    let radius = options.theme.scroll_area_container().corner_radius;
    let (mut clamped_scroll_offsets, mut scroll_content_lens, mut scroll_viewports) =
        apply_scroll_offsets(
            tree,
            &mut layout_result,
            tree.nodes().map(|node| node.id),
            options.scroll_offsets,
            hairline,
            radius,
        );
    for layer in &mut layers {
        // See `lists_within`.
        let card = alert_dialog_panel(source.tree())
            .map(|(_, panel)| panel.id)
            .is_some_and(|card| {
                select_list::is_panel(source.tree(), layer.panel)
                    && mikui_core::components::overlay::contains(source.tree(), card, layer.trigger)
            });
        if card
            || !fixed_layers::place(
                source.tree(),
                layer,
                layer_viewport,
                &layout_result,
                &scroll_viewports,
                &registered_measure,
                options.viewport.width,
                &mut stats.select_lists,
            )
        {
            continue;
        }
        select_list::note_placed(
            source.tree(),
            registry,
            layer,
            &stats.select_lists,
            &layout_result,
            options.scroll_offsets,
        );
        let offsets = select_list::offsets(
            source.tree(),
            layer.panel,
            &stats.select_lists,
            options.scroll_offsets,
        );
        let bounds = fixed_layers::layout_rect(layer.rect);
        match &mut source {
            WalkTree::Read(tree) => layout_result.insert_fixed(
                tree,
                &registered_measure,
                viewport.width,
                layer.panel,
                bounds,
            ),
            WalkTree::Write(tree) => layout_result
                .insert_windowed_fixed(
                    tree,
                    &registered_measure,
                    viewport.width,
                    options.scroll_offsets,
                    layer.panel,
                    bounds,
                )
                .map_err(|error| MikuiError::Rendering(error.to_string()))?,
        }
        if layout_result.get(layer.panel).is_none() {
            continue;
        }
        let tree = source.tree();
        // Fixed subtrees have just entered layout. Project their retained
        // controls before translating any scroll area within the panel.
        crate::components::navigation_menu::retained::place_controls(
            tree,
            &mut layout_result,
            focused_node,
            options.viewport.width,
        );
        let nodes = subtree_node_ids(tree, layer.panel, false)
            .into_iter()
            .chain(std::iter::once(layer.panel));
        let (offsets, lengths, viewports) = apply_scroll_offsets(
            tree,
            &mut layout_result,
            nodes,
            &offsets,
            // A list's viewport has no frame: its panel clips it.
            if select_list::is_panel(tree, layer.panel) {
                0.
            } else {
                hairline
            },
            if select_list::is_panel(tree, layer.panel) {
                0.
            } else {
                radius
            },
        );
        clamped_scroll_offsets.extend(offsets);
        scroll_content_lens.extend(lengths);
        scroll_viewports.extend(viewports);
    }
    // A fixed panel can also materialize rows, retiring the old focus.
    let tree = source.tree();
    apply_paint_offsets(
        tree,
        &mut layout_result,
        &mut scroll_viewports,
        &mut stats.raised,
    );
    if let Some(end) = options.armed_node.and_then(|id| {
        let NodeKind::Button(button) = &tree.get(id)?.kind else {
            return None;
        };
        (!button.disabled)
            .then_some(tree.presentation::<mikui_runtime::view_geometry::InlineEndContent>(id)?)
    }) {
        // Move the passive contents by the same visual offset as their button.
        let shift = mikui_layout::Point::new(0.0, mikui_style::button::ACTIVE_OFFSET as f32);
        layout_result.translate(end.child, shift);
        for id in subtree_node_ids(tree, end.child, false) {
            layout_result.translate(id, shift);
        }
    }
    focused_node = focused_node.filter(|&id| tree.get(id).is_some());
    logical_focus = logical_focus.filter(|&id| tree.get(id).is_some());
    stats.focus_path = std::iter::successors(focused_node, |&id| tree.get(id)?.parent).collect();
    // Rows are mounted by now.
    if let Some(selection) = selection.as_deref_mut() {
        selection.prepare(tree, options.viewport.width, popovers);
    }
    let selected = selection.as_deref();
    // A command highlight can move without revising either item button.
    let highlighted_node = logical_focus
        .and_then(|id| mikui_core::components::command::highlighted_button_id(tree, id));
    let cache = cache.and_then(|cache| {
        if focused_node != options.focused_node {
            // Retained renderers may have read the previous focus.
            cache.entries.clear();
        }
        #[cfg(test)]
        if let Some(probe) = &mut cache.custom_probe {
            probe.eligible_hits = 0;
            let builtin = registry.probe_has_builtin_separator();
            if probe.builtin != builtin {
                cache.entries.clear();
                probe.builtin = builtin;
            }
        }
        cache.invalidate_if_stale(
            tree.epoch(),
            options.viewport,
            options.theme,
            options.text_system.font_registry_revision()?,
            measure.text_faces(),
            registry.device_pixel_ratio,
            highlighted_node,
        );
        cache.prune_removed(tree);
        cache.evict_hovered(tree, options.hovered_node);
        #[cfg(test)]
        if let Some(tape) = &mut cache.copy_probe {
            tape.retain(cache.entries.keys().copied().collect());
        }
        Some(cache)
    });
    // Scroll state of the lists that popovers hold, laid out while painting.
    let mut nested = (HashMap::new(), HashMap::new(), HashMap::new());
    // A custom renderer can walk another tree with this registry.
    let _faces = registry.enter_text_faces(measure.text_faces());
    let outer_editor = registry.editor.replace(EditorPaint {
        composing,
        caret: None,
    });
    {
        let mut ctx = WgpuRenderCtx {
            tree,
            registry,
            scene: &mut scene,
            theme: &options.theme,
            hits: &mut hit_tests,
            viewport_width: options.viewport.width,
            cursor_y: 0.0,
            content_x: 0.0,
            resolved_size: None,
            current_foreground: seed_ambient_foreground(&options.theme),
            // #506 review round 6: prefer the caller's own
            // `root_backdrop` — the real, concretely-known color behind
            // the whole tree (see that field's own doc comment for why
            // this can't be derived from a theme token) — and only fall
            // back to the `tokens.surface` guess (round 5's own seed,
            // forced opaque: nothing sits further behind the root) when
            // the caller doesn't know it.
            current_background: seed_ambient_background(&options.theme, options.root_backdrop),
            text_system: options.text_system,
            scroll_offsets: &clamped_scroll_offsets,
            scroll_content_lens: &scroll_content_lens,
            scroll_viewports: &scroll_viewports,
            hovered_node: options.hovered_node,
            armed_node: options.armed_node,
            highlighted_node,
            focused_node,
            slug_font_id: options.slug_font_id,
            caret_visible: options.caret_visible,
            focus_ring_fade_delta: options.focus_ring_fade_delta,
            blend_space: options.blend_space,
            supports_disabled_layers,
        };

        if let Some(root) = tree.get(tree.root()) {
            // #267 review follow-up: `walk_node` applies this same
            // push/pop bracket for *every other* node in the tree, reading
            // `node.transform` — but the root is never itself passed to
            // `walk_node` (this is the one spot that starts painting from
            // `root.children` directly, same as `mikui_layout::
            // compute_layout`'s own `flatten` — see that function's doc:
            // "the synthetic Root never gets a rect of its own"), so a
            // transform mutator (`set_rotation`/`set_scale`/`set_opacity`)
            // called on `tree.root()` was silently never rendered. The
            // root never has a laid-out rect to center on (confirmed by
            // the same `compute_layout` doc above), so its pivot is the
            // viewport's own center — the same default `transform-origin:
            // 50% 50%` a CSS `transform` uses with no explicit origin,
            // matching `mikui-web`'s own default for the same mutator.
            let root_transform = root.transform;
            let has_root_transform = !root_transform.is_identity();
            if has_root_transform {
                let pivot = Rect::new(Point::new(0.0, 0.0), options.viewport).center();
                ctx.scene.push_transform(crate::types::NodeTransform {
                    pivot,
                    rotation: root_transform.rotation,
                    scale: root_transform.scale,
                    opacity: root_transform.opacity,
                });
            }
            let root_hits_start = ctx.hits.len();
            let result = walk_children(
                tree,
                &root.children,
                &mut ctx,
                &WalkLayout {
                    geometry: &layout_result,
                    text_offsets,
                    text_measure: &measure,
                    labels,
                    selection: selected,
                },
                0.0,
                &mut layouts,
                cache,
                &mut stats,
            );
            if has_root_transform {
                ctx.scene.pop_transform();
                let pivot = Rect::new(Point::new(0.0, 0.0), options.viewport).center();
                tag_hits_with_transform(
                    ctx.hits,
                    root_hits_start,
                    crate::types::Affine2::around_pivot(
                        pivot,
                        root_transform.rotation,
                        root_transform.scale,
                    ),
                );
            }
            result?;
        }

        if let Some((id, _)) = sidebar_overlay {
            if let (Some(panel), Some(rect)) = (tree.get(id), node_rect(&layout_result, id)) {
                crate::components::dialog_backdrop(ctx.scene, &options.theme.dialog());
                ctx.hits.clear();
                ctx.scene.push_clip(rect);
                let result = render_view(
                    tree,
                    panel,
                    &mut ctx,
                    &WalkLayout {
                        geometry: &layout_result,
                        text_offsets,
                        text_measure: &measure,
                        labels,
                        selection: selected,
                    },
                    rect,
                    &mut layouts,
                    None,
                    &mut stats,
                );
                ctx.scene.pop_clip();
                result?;
                ctx.hits.retain_mut(|hit| {
                    let clip = hit
                        .clip_rect
                        .map_or(rect, |existing| rect.intersect(existing));
                    hit.clip_rect = Some(clip);
                    let overlap = clip.intersect(hit.rect);
                    overlap.size.width > 0.0 && overlap.size.height > 0.0
                });
            }
        }
        painted_cards = hover_card::paint(tree, &mut ctx, &measure, &layouts, &scroll_viewports);

        fixed_layers::paint(
            tree,
            &layers,
            layer_viewport,
            &mut ctx,
            &WalkLayout {
                geometry: &layout_result,
                text_offsets,
                text_measure: &measure,
                labels,
                selection: selected,
            },
            &mut layouts,
            &mut stats,
            scrim_in_alpha,
        )?;
        // A card painted after the floating panels covers them, so the lists
        // of the Selects it holds are placed and painted after it.
        macro_rules! lists_within {
            ($inside:expr) => {
                for layer in &mut layers {
                    if !select_list::is_panel(tree, layer.panel)
                        || !$inside(layer.trigger)
                        || !fixed_layers::place(
                            tree,
                            layer,
                            layer_viewport,
                            &layout_result,
                            &scroll_viewports,
                            &registered_measure,
                            options.viewport.width,
                            &mut stats.select_lists,
                        )
                    {
                        continue;
                    }
                    select_list::note_placed(
                        tree,
                        registry,
                        layer,
                        &stats.select_lists,
                        &layout_result,
                        options.scroll_offsets,
                    );
                    let offsets = select_list::offsets(
                        tree,
                        layer.panel,
                        &stats.select_lists,
                        options.scroll_offsets,
                    );
                    layout_result.insert_fixed(
                        tree,
                        &registered_measure,
                        viewport.width,
                        layer.panel,
                        fixed_layers::layout_rect(layer.rect),
                    );
                    let nodes = subtree_node_ids(tree, layer.panel, false)
                        .into_iter()
                        .chain(std::iter::once(layer.panel));
                    let (offsets, lengths, viewports) =
                        apply_scroll_offsets(tree, &mut layout_result, nodes, &offsets, 0., 0.);
                    // The context lends the maps of the nodes already laid out;
                    // the list draws with its own added.
                    let mut all_offsets = ctx.scroll_offsets.clone();
                    let mut all_lengths = ctx.scroll_content_lens.clone();
                    let mut all_viewports = ctx.scroll_viewports.clone();
                    all_offsets.extend(offsets.iter().map(|(&id, &at)| (id, at)));
                    all_lengths.extend(lengths.iter().map(|(&id, &len)| (id, len)));
                    all_viewports.extend(viewports.iter().map(|(&id, &area)| (id, area)));
                    nested.0.extend(offsets);
                    nested.1.extend(lengths);
                    nested.2.extend(viewports);
                    fixed_layers::paint(
                        tree,
                        std::slice::from_ref(layer),
                        layer_viewport,
                        &mut WgpuRenderCtx {
                            tree: ctx.tree,
                            registry: ctx.registry,
                            scene: &mut *ctx.scene,
                            theme: ctx.theme,
                            hits: &mut *ctx.hits,
                            viewport_width: ctx.viewport_width,
                            cursor_y: ctx.cursor_y,
                            content_x: ctx.content_x,
                            resolved_size: ctx.resolved_size,
                            current_foreground: ctx.current_foreground,
                            current_background: ctx.current_background,
                            blend_space: ctx.blend_space,
                            supports_disabled_layers: ctx.supports_disabled_layers,
                            text_system: ctx.text_system,
                            scroll_offsets: &all_offsets,
                            scroll_content_lens: &all_lengths,
                            scroll_viewports: &all_viewports,
                            hovered_node: ctx.hovered_node,
                            armed_node: ctx.armed_node,
                            highlighted_node: ctx.highlighted_node,
                            focused_node: ctx.focused_node,
                            slug_font_id: ctx.slug_font_id,
                            caret_visible: ctx.caret_visible,
                            focus_ring_fade_delta: ctx.focus_ring_fade_delta,
                        },
                        &WalkLayout {
                            geometry: &layout_result,
                            text_offsets,
                            text_measure: &measure,
                            labels,
                            selection: selected,
                        },
                        &mut layouts,
                        &mut stats,
                        scrim_in_alpha,
                    )?;
                }
            };
        }
        // The legacy modal owns input above the fixed pane containing its trigger.
        if let Some((trigger, panel)) = alert_dialog_panel(tree) {
            let visible =
                modal_viewport.unwrap_or(Rect::new(Point::new(0.0, 0.0), options.viewport));
            let geometry = if mikui_core::components::dialog::is_dialog(tree, trigger) {
                generic_dialog
                    .filter(|(id, _, _)| *id == trigger)
                    .map(|(_, rect, footer)| (rect, footer))
            } else {
                in_reach(visible, anchor_viewport, |visible| {
                    layout_result
                        .insert_alert_dialog(
                            tree,
                            &registered_measure,
                            viewport.width,
                            panel.id,
                            visible,
                        )
                        .map(|(rect, footer)| (rect, Some(footer)))
                })
            };
            if let Some((rect, footer)) = geometry {
                let rect = Rect::new(
                    Point::new(rect.origin.x, rect.origin.y),
                    Size::new(rect.size.width, rect.size.height),
                );
                ctx.hits.clear();
                let scrim = tree
                    .presentation::<mikui_style::element::Scrim>(panel.id)
                    .copied()
                    .unwrap_or(mikui_style::element::Scrim::NONE);
                let frame = tree
                    .presentation::<mikui_style::modal::ModalFrame>(panel.id)
                    .copied()
                    .unwrap_or(mikui_style::modal::FRAME);
                paint_alert_dialog(&mut ctx, rect, footer, scrim, frame, scrim_in_alpha);
                ctx.scene.push_clip(rect);
                ctx.scene
                    .push_clip_rounded(rect, CornerRadii::all(frame.panel.radius));
                render_view(
                    tree,
                    panel,
                    &mut ctx,
                    &WalkLayout {
                        geometry: &layout_result,
                        text_offsets,
                        text_measure: &measure,
                        labels,
                        selection: selected,
                    },
                    rect,
                    &mut layouts,
                    None,
                    &mut stats,
                )?;
                ctx.scene.pop_clip();
                ctx.scene.pop_clip();
                for hit in ctx.hits.iter_mut() {
                    hit.clip_rect = Some(
                        hit.clip_rect
                            .map_or(rect, |existing| existing.intersect(rect)),
                    );
                }
                paint_alert_dialog_link(&mut ctx, trigger, panel, &mut layout_result, &mut layouts);
                let inside = |id| mikui_core::components::overlay::contains(tree, panel.id, id);
                lists_within!(inside);
            }
        }
        // The trigger has already been translated and clipped by its scroll
        // ancestors. Paint each panel *after* those clips, in opening order.
        let mut panels = popovers
            .into_iter()
            .flat_map(|owner| owner.panels())
            .peekable();
        let visible = anchor_viewport
            .or(modal_viewport)
            .unwrap_or(Rect::new(Point::new(0.0, 0.0), options.viewport));
        while let Some(parts) = panels.next() {
            use mikui_core::{components::popover, geometry as geo};
            let Some(anchor) = ctx
                .hits
                .iter()
                .find(|hit| hit.node == parts.trigger)
                .and_then(|hit| hit.visible_anchor(options.viewport))
                .map(|anchor| anchor.intersect(visible))
                .filter(|anchor| anchor.size.width > 0.0 && anchor.size.height > 0.0)
            else {
                break;
            };
            let Some(body) = tree.get(parts.body) else {
                break;
            };
            let width = visible.size.width.min(288.0);
            layout_result.insert_overlay(
                tree,
                &registered_measure,
                viewport.width,
                (parts.trigger, parts.panel),
                width,
                |size| {
                    let placed = popover::place_popup(
                        geo::Rect::new(
                            geo::Point::new(
                                anchor.origin.x - visible.origin.x,
                                anchor.origin.y - visible.origin.y,
                            ),
                            geo::Size::new(anchor.size.width, anchor.size.height),
                        ),
                        geo::Size::new(size.width, size.height),
                        geo::Size::new(visible.size.width, visible.size.height),
                        4.0,
                    );
                    mikui_layout::Rect::new(
                        mikui_layout::Point::new(
                            placed.origin.x + visible.origin.x,
                            placed.origin.y + visible.origin.y,
                        ),
                        mikui_layout::Size::new(placed.size.width, placed.size.height),
                    )
                },
            );
            let Some(rect) = node_rect(&layout_result, parts.body) else {
                break;
            };
            // Keep the focused control visible on short windows.
            let target = panels.peek().map(|next| next.trigger).or(logical_focus);
            if let Some(focus) = target
                .filter(|&id| parts.contains(tree, id))
                .and_then(|id| {
                    let bounds = node_rect(&layout_result, id)?;
                    Some(select_highlight_rect(tree, id, bounds).unwrap_or(bounds))
                })
            {
                let margin = (rect.size.height - focus.size.height).clamp(0.0, 4.0);
                let offset = (focus.height_end() - rect.height_end() + margin).max(0.0);
                if offset > 0.0 {
                    let ids: Vec<_> = layout_result
                        .iter()
                        .map(|(id, _)| id)
                        .filter(|&id| {
                            id != parts.panel && id != parts.body && parts.contains(tree, id)
                        })
                        .collect();
                    for id in ids {
                        layout_result.translate(id, mikui_layout::Point::new(0.0, -offset));
                    }
                }
            }
            let start = ctx.hits.len();
            ctx.scene.push_clip(rect);
            let result = render_card(
                tree,
                body,
                &mut ctx,
                &WalkLayout {
                    geometry: &layout_result,
                    text_offsets,
                    text_measure: &measure,
                    labels,
                    selection: selected,
                },
                rect,
                &mut layouts,
                None,
                &mut stats,
            );
            ctx.scene.pop_clip();
            result?;
            for hit in &mut ctx.hits[start..] {
                hit.clip_rect = Some(
                    hit.clip_rect
                        .map_or(rect, |existing| rect.intersect(existing)),
                );
            }
            lists_within!(|trigger| parts.contains(tree, trigger));
        }
        // Above everything, taking no input: nothing of these is kept.
        for placed in select_list::leaving(tree, registry, &layout_result) {
            let layer = placed.layer;
            let mut geometry = mikui_layout::LayoutResult::default();
            geometry.insert_leaving(
                tree,
                &registered_measure,
                viewport.width,
                layer.panel,
                fixed_layers::layout_rect(layer.rect),
            );
            let mut offsets = options.scroll_offsets.clone();
            if let Some(&area) = tree.get(layer.panel).and_then(|node| node.children.first()) {
                offsets.insert(area, placed.scroll);
            }
            let nodes = subtree_node_ids(tree, layer.panel, false)
                .into_iter()
                .chain(std::iter::once(layer.panel));
            let (offsets, lengths, viewports) =
                apply_scroll_offsets(tree, &mut geometry, nodes, &offsets, 0., 0.);
            stats.select_lists.push((layer.panel, placed.state));
            let painted = fixed_layers::paint(
                tree,
                std::slice::from_ref(&layer),
                layer_viewport,
                &mut WgpuRenderCtx {
                    tree: ctx.tree,
                    registry: ctx.registry,
                    scene: &mut *ctx.scene,
                    theme: ctx.theme,
                    hits: &mut Vec::new(),
                    viewport_width: ctx.viewport_width,
                    cursor_y: ctx.cursor_y,
                    content_x: ctx.content_x,
                    resolved_size: ctx.resolved_size,
                    current_foreground: ctx.current_foreground,
                    current_background: ctx.current_background,
                    blend_space: ctx.blend_space,
                    supports_disabled_layers: ctx.supports_disabled_layers,
                    text_system: ctx.text_system,
                    scroll_offsets: &offsets,
                    scroll_content_lens: &lengths,
                    scroll_viewports: &viewports,
                    hovered_node: None,
                    armed_node: None,
                    highlighted_node: None,
                    focused_node: None,
                    slug_font_id: ctx.slug_font_id,
                    caret_visible: ctx.caret_visible,
                    focus_ring_fade_delta: ctx.focus_ring_fade_delta,
                },
                &WalkLayout {
                    geometry: &geometry,
                    text_offsets,
                    text_measure: &measure,
                    labels,
                    selection: selected,
                },
                &mut Vec::new(),
                &mut stats,
                scrim_in_alpha,
            );
            stats.select_lists.pop();
            painted?;
        }
        paint_automatic_tooltip(
            tree,
            &mut ctx,
            &measure,
            anchor_viewport.unwrap_or(visible),
            logical_focus,
            dismissed_tooltip,
        );
    }

    // A modal drops the hits of what it covers.
    let caret_rect = registry
        .editor
        .replace(outer_editor)
        .caret
        .filter(|&(id, _)| hit_tests.iter().any(|hit| hit.node == id))
        .map(|(_, rect)| rect);
    clamped_scroll_offsets.extend(nested.0);
    scroll_content_lens.extend(nested.1);
    scroll_viewports.extend(nested.2);

    if let Some(selection) = selection {
        selection.take_texts(&mut hit_tests);
    }

    if let Some(snapshot) = snapshot {
        let mut captured = WalkSnapshot {
            frames: frames::FrameSnapshot::capture(
                tree,
                &layout_result,
                &scroll_viewports,
                options.viewport,
                registry,
                #[cfg(native_shell)]
                menubars.is_some(),
                #[cfg(not(native_shell))]
                false,
                frames::OverlayFrames {
                    sidebar: sidebar_overlay.map(|(panel, _)| panel),
                    viewport: visible,
                },
            ),
            layout: layout_result,
            focused_node: logical_focus,
        };
        captured.frames.tooltips = registry.painted_tooltips.take();
        captured.frames.hover_cards = painted_cards;
        captured.frames.record_clips(&scene, &stats.marks);
        *snapshot = Some(captured);
    }

    #[cfg(test)]
    LAST_WALK.set(stats.counts);
    Ok((
        WalkOutput {
            scene,
            hit_tests,
            layouts,
            scroll_offsets: clamped_scroll_offsets,
            select_lists: stats.select_lists,
            scroll_content_lens,
            scroll_viewports,
            caret_rect,
        },
        stats.counts,
    ))
}

/// Walks `children` in document order. `container_content_x` and
/// `ctx.cursor_y` (as seeded by the caller) are the fallback position a
/// `Custom` node with no [`mikui_layout::LayoutResult`] entry of its own
/// (an overlay node, per [`WgpuLeafMeasure::is_overlay`]) gets handed
/// through `ctx.content_x`/`ctx.cursor_y` — every other node's position
/// comes straight from the precomputed layout, not from any running
/// cursor this function tracks itself. `ctx.resolved_size` mirrors this
/// same fallback-vs-real split on the size axis (#580/#598 review
/// follow-up) — `None` for that same overlay case, the node's own
/// computed [`crate::types::Size`] otherwise.
#[allow(clippy::too_many_arguments)] // #287 added `layout`; every argument is load-bearing walk state, same escape hatch as `components::button`.
fn walk_children(
    tree: &AppTree,
    children: &[NodeId],
    ctx: &mut WgpuRenderCtx<'_>,
    layout: &WalkLayout<'_>,
    container_content_x: f32,
    layouts: &mut Vec<NodeLayout>,
    mut cache: Option<&mut WalkCache>,
    stats: &mut WalkTraversal<'_>,
) -> Result<(), MikuiError> {
    let mut flow_cursor_y = ctx.cursor_y;
    // Keep fallback positions in document order even when a branch is
    // raised for painting. Ordinary frames need no extra allocation.
    let mut ordered = Vec::new();
    if children.len() > 1
        && !stats.raised.is_empty()
        && children.iter().any(|id| stats.raised.contains(id))
    {
        let mut fallback = flow_cursor_y;
        for id in children {
            ordered.push((id, Some(fallback)));
            if let Some(r) = node_rect(layout.geometry, *id) {
                fallback = r.height_end();
            }
        }
        ordered.sort_by_key(|(id, _)| stats.raised.contains(id));
    }
    let in_order = children
        .iter()
        .take(if ordered.is_empty() {
            children.len()
        } else {
            0
        })
        .map(|id| (id, None));
    for (child_id, fallback) in in_order.chain(ordered) {
        let Some(node) = tree.get(*child_id) else {
            continue;
        };
        // #473: resolve against `ctx.viewport_width` — the same width
        // `mikui_layout::flex::is_visible` already used to decide whether
        // this node got a rect at all (`layout`, below). A raw
        // `node.resolved.hidden` read here would disagree with the layout
        // pass for a `hidden sm:block` node once the viewport is wide
        // enough to show it — the same "layout and paint must agree"
        // discipline #437 established for `Input`'s font size.
        if tree
            .presentation::<mikui_runtime::view_geometry::OutOfFlow>(*child_id)
            .is_some()
            || tree.is_node_hidden_at(node, ctx.viewport_width)
            || node.class.raw().split_whitespace().any(|token| {
                matches!(
                    token,
                    "alert-dialog-panel" | "alert-dialog-description-link"
                )
            })
            || matches!(&node.kind, NodeKind::Custom { type_name, props }
                if type_name == mikui_core::components::popover::TYPE_NAME || crate::sidebar::is_mobile(type_name, props))
        {
            continue;
        }
        let rect = node_rect(layout.geometry, node.id);
        if rect.is_none()
            && crate::components::navigation_menu::retained::props(
                node,
                crate::components::navigation_menu::retained::CONTROL,
            )
            .is_some()
        {
            continue;
        }
        // Overlays and descendants recursed into without a container layout
        // use the parent content edge and running flow position.
        ctx.content_x = rect.map(|r| r.origin.x).unwrap_or(container_content_x);
        ctx.cursor_y = rect
            .map(|r| r.origin.y)
            .unwrap_or_else(|| fallback.unwrap_or(flow_cursor_y));
        // #580/#598 review follow-up: the same `rect`'s own `size`, for a
        // custom renderer (`SliderRenderer`) that needs its real allocated
        // width/height — already honoring a class like `w-80` via
        // `WgpuLeafMeasure::measure_custom`'s own `"slider"` arm — not
        // just its position.
        ctx.resolved_size = rect.map(|r| r.size);
        walk_node_or_cached(
            tree,
            node,
            ctx,
            layout,
            rect,
            layouts,
            cache.as_deref_mut(),
            stats,
        )?;
        if let Some(r) = rect {
            // Only a node that actually occupies flow space (i.e. has a
            // real rect) advances the fallback cursor — an overlay node
            // must not disturb where the *next* sibling's fallback would
            // land, matching the pre-#287 `is_flow_excluded` contract.
            flow_cursor_y = r.height_end();
        }
    }
    Ok(())
}

/// Try a cache hit for `node`'s subtree before falling back to a real
/// [`walk_node`] (#229). With `cache: None` (the stateless [`walk_app_tree`]
/// path) this is just a thin, allocation-free pass-through to `walk_node`.
///
/// A hit requires `node.id`'s cached entry to match *exactly* on
/// `subtree_revision`, the node's own computed `rect`, and the inherited
/// foreground/background (#506 review round 5: a disabled `Button` dims
/// toward the real ambient background, so a cached subtree keyed on
/// foreground alone could replay under the wrong one) — see the module
/// docs for why no translation is attempted.
/// A node with no computed `rect` (an overlay `Custom` node) is never
/// served from — or written into — the cache at all; it has nothing
/// position-stable to key on. On a hit, the cached primitives/hits/layouts
/// are cloned into the live output — no layout math, no text measurement,
/// no registry dispatch.
///
/// On a miss, this calls through to [`walk_node`] and, provided the walk
/// touched no `NodeKind::Custom` node anywhere inside it, captures the
/// newly-appended primitives/hits/layouts into a fresh cache entry so the
/// *next* frame can hit.
#[allow(clippy::too_many_arguments)] // #287 added `layout`/`rect`; every argument is load-bearing walk state, same escape hatch as `components::button`.
fn walk_node_or_cached(
    tree: &AppTree,
    node: &mikui_runtime::Node,
    ctx: &mut WgpuRenderCtx<'_>,
    layout: &WalkLayout<'_>,
    rect: Option<Rect>,
    layouts: &mut Vec<NodeLayout>,
    cache: Option<&mut WalkCache>,
    stats: &mut WalkTraversal<'_>,
) -> Result<(), MikuiError> {
    // A binding's target list can change without revising any child node.
    #[cfg(not(target_arch = "wasm32"))]
    let cache = cache.filter(|_| {
        tree.binding::<mikui_core::components::view_input::ViewInput>(node.id)
            .is_none()
    });
    let Some(cache) = cache else {
        stats.counts.walked += 1;
        return walk_node(tree, node, ctx, layout, rect, layouts, None, stats);
    };
    let (Some(subtree_revision), Some(rect)) = (tree.subtree_revision(node.id), rect) else {
        stats.counts.walked += 1;
        return walk_node(tree, node, ctx, layout, rect, layouts, Some(cache), stats);
    };

    let key = CacheKey {
        rtl: layout.geometry.is_rtl(node.id),
        subtree_revision,
        rect,
        foreground: ctx.current_foreground,
        background: ctx.current_background,
        blend_space: ctx.blend_space,
        supports_disabled_layers: ctx.supports_disabled_layers,
        selection: layout
            .selection
            .map_or(0, |selection| selection.key(node.id)),
        ring_clip: stats
            .focus_path
            .contains(&node.id)
            .then(|| open_clip(ctx.scene))
            .flatten(),
    };

    if let Some(entry) = cache.entries.get(&node.id) {
        if entry.key == key && entry.marks.serve(&stats.marks) {
            #[cfg(test)]
            if let Some(probe) = &mut cache.custom_probe {
                probe.eligible_hits += u32::from(probe.roots.contains(&node.id));
            }
            #[cfg(test)]
            if let Some(tape) = &mut cache.copy_probe {
                tape.hit(node.id, key);
            }
            stats.marks.replay(&entry.marks, ctx.scene);
            if let Some(selection) = layout.selection {
                selection.replay(&entry.texts);
            }
            ctx.scene
                .primitives
                .extend(entry.primitives.iter().cloned());
            ctx.hits.extend(entry.hits.iter().cloned());
            layouts.extend(entry.layouts.iter().copied());
            stats.counts.reused += 1;
            return Ok(());
        }
    }

    stats.counts.walked += 1;
    let saved_saw_custom = stats.saw_custom;
    stats.saw_custom = false;
    let asked = ctx.registry.transitions.borrow().asked();
    let primitives_start = ctx.scene.primitives.len();
    let hits_start = ctx.hits.len();
    let layouts_start = layouts.len();
    let marks_start = stats.marks.len();
    let texts_start = layout.selection.map_or(0, |selection| selection.mark());

    walk_node(
        tree,
        node,
        ctx,
        layout,
        Some(rect),
        layouts,
        Some(cache),
        stats,
    )?;

    stats.saw_custom |= ctx.registry.transitions.borrow().asked() != asked;
    let subtree_saw_custom = stats.saw_custom;
    stats.saw_custom = saved_saw_custom || subtree_saw_custom;

    if subtree_saw_custom {
        // Never cache a subtree a `Custom` renderer touched (#229 — see the
        // module docs): its output can depend on state that lives outside
        // the tree entirely, so `subtree_revision` cannot prove it's safe
        // to reuse. Drop any stale entry rather than leave it around.
        cache.entries.remove(&node.id);
        #[cfg(test)]
        if let Some(tape) = &mut cache.copy_probe {
            tape.remove(node.id);
        }
    } else {
        cache.entries.insert(
            node.id,
            CacheEntry {
                key,
                primitives: ctx.scene.primitives[primitives_start..].to_vec(),
                hits: ctx.hits[hits_start..].to_vec(),
                layouts: layouts[layouts_start..].to_vec(),
                marks: stats.marks.since(marks_start, primitives_start),
                texts: layout
                    .selection
                    .map_or_else(Vec::new, |selection| selection.since(texts_start)),
            },
        );
        #[cfg(test)]
        if let Some(tape) = &mut cache.copy_probe {
            tape.capture(node.id, &cache.entries[&node.id]);
        }
    }
    Ok(())
}

/// Dispatch `node` to its own renderer, bracketed by a [`Primitive::PushTransform`]/
/// [`Primitive::PopTransform`] pair when `node.transform` (#267) is not
/// [`mikui_runtime::Transform::is_identity`] — an untransformed node (the
/// overwhelming majority of any real tree) pushes neither marker, so this
/// costs nothing beyond the identity check itself. The pivot is `node`'s own
/// laid-out rect center (or the flow position when the node has no rect)
/// — see [`mikui_runtime::Transform`]'s own doc for why
/// there is no separate pivot field. Bracketing the *whole* dispatch (not
/// just this node's own chrome) means a container's children, pushed by its
/// own recursive `walk_children` call inside [`walk_node_dispatch`], land
/// between the two markers too — the transform cascades onto them exactly
/// the way a nested CSS `transform` does on `mikui-web`'s DOM backend (see
/// [`crate::types::ActiveTransform::compose_local`] for how nested scopes
/// compose).
#[allow(clippy::too_many_arguments)] // Same escape hatch as `walk_node_dispatch` below.
fn walk_node(
    tree: &AppTree,
    node: &mikui_runtime::Node,
    ctx: &mut WgpuRenderCtx<'_>,
    layout: &WalkLayout<'_>,
    rect: Option<Rect>,
    layouts: &mut Vec<NodeLayout>,
    cache: Option<&mut WalkCache>,
    stats: &mut WalkTraversal<'_>,
) -> Result<(), MikuiError> {
    let mut transform = node.transform;
    let motion = tree.presentation::<mikui_style::element::PaintMotion>(node.id);
    if let Some(frame) = motion {
        transform.opacity *= frame.opacity;
        transform.scale *= frame.scale;
    }
    let has_transform = !transform.is_identity();
    // The pivot is fixed before the dispatch: the flow-position fallback
    // moves as the subtree advances `ctx.cursor_y`, and hit testing must
    // use the pivot paint used (#1205).
    let bounds = rect
        .unwrap_or_else(|| Rect::new(Point::new(ctx.content_x, ctx.cursor_y), Size::new(0.0, 0.0)));
    let pivot = motion.map_or_else(
        || bounds.center(),
        |frame| {
            Point::new(
                bounds.origin.x + bounds.size.width * frame.origin[0],
                bounds.origin.y + bounds.size.height * frame.origin[1],
            )
        },
    );
    if has_transform {
        ctx.scene.push_transform(crate::types::NodeTransform {
            pivot,
            rotation: transform.rotation,
            scale: transform.scale,
            opacity: transform.opacity,
        });
    }
    let hits_start = ctx.hits.len();
    let floating_start = stats.floating.len();
    stats.marks.record(node.id, false, ctx.scene);
    let result = walk_node_dispatch(tree, node, ctx, layout, rect, layouts, cache, stats);
    if has_transform {
        ctx.scene.pop_transform();
        // #1205: entries emitted inside this scope were painted under it.
        let local = crate::types::Affine2::around_pivot(pivot, transform.rotation, transform.scale);
        tag_hits_with_transform(ctx.hits, hits_start, local);
        for floating in &mut stats.floating[floating_start..] {
            floating.primitives.insert(
                0,
                Primitive::PushTransform(crate::types::NodeTransform {
                    pivot,
                    rotation: transform.rotation,
                    scale: transform.scale,
                    opacity: transform.opacity,
                }),
            );
            floating.primitives.push(Primitive::PopTransform);
            tag_hits_with_transform(&mut floating.hits, 0, local);
        }
    }
    result
}

/// Record on every hit entry from `start` the transform scope `local` that
/// painted it (#1205). The inner scope tags first, so an entry under nested
/// scopes ends up with `outer ∘ inner` — the same order
/// [`crate::types::ActiveTransform::compose_local`] paints with.
fn tag_hits_with_transform(hits: &mut [HitTestEntry], start: usize, local: crate::types::Affine2) {
    let Some(range) = hits.get_mut(start..) else {
        return;
    };
    for hit in range {
        hit.transform = Some(match hit.transform {
            Some(inner) => local.compose(&inner),
            None => local,
        });
    }
}

#[allow(clippy::too_many_arguments)] // #287 added `layout`/`rect`; every argument is load-bearing walk state, same escape hatch as `components::button`.
fn walk_node_dispatch(
    tree: &AppTree,
    node: &mikui_runtime::Node,
    ctx: &mut WgpuRenderCtx<'_>,
    layout: &WalkLayout<'_>,
    rect: Option<Rect>,
    layouts: &mut Vec<NodeLayout>,
    cache: Option<&mut WalkCache>,
    stats: &mut WalkTraversal<'_>,
) -> Result<(), MikuiError> {
    // Keep the flow-position fallback for legacy renderers that recurse
    // without declaring container layout.
    let fallback_rect = || Rect::new(Point::new(ctx.content_x, ctx.cursor_y), Size::new(0.0, 0.0));
    if mikui_core::components::view_input::editor_target(tree, node.id).is_some() {
        let rect = rect.unwrap_or_else(fallback_rect);
        ctx.hits.push(HitTestEntry {
            rect,
            node: node.id,
            action: None,
            disabled: false,
            corner_radii: CornerRadii::all(0.0),
            clip_rect: None,
            rounded_clip: None,
            value_rect: None,
            transform: None,
        });
    }
    match &node.kind {
        NodeKind::Root => {
            // Walked from the top-level entry; recurse defensively in
            // case a Root ever appears as a child (it should not, per
            // AppTree's contract).
            walk_children(
                tree,
                &node.children,
                ctx,
                layout,
                ctx.content_x,
                layouts,
                cache,
                stats,
            )?;
        }
        NodeKind::View(_) if avatar::is_avatar(node) => {
            avatar::render(
                node,
                ctx,
                layout,
                rect.unwrap_or_else(fallback_rect),
                layouts,
            );
        }
        NodeKind::View(_) => render_view(
            tree,
            node,
            ctx,
            layout,
            rect.unwrap_or_else(fallback_rect),
            layouts,
            cache,
            stats,
        )?,
        NodeKind::Custom { type_name, .. } if type_name == crate::sidebar::PANEL => render_view(
            tree,
            node,
            ctx,
            layout,
            rect.unwrap_or_else(fallback_rect),
            layouts,
            cache,
            stats,
        )?,
        NodeKind::Card(_) => render_card(
            tree,
            node,
            ctx,
            layout,
            rect.unwrap_or_else(fallback_rect),
            layouts,
            cache,
            stats,
        )?,
        NodeKind::ScrollArea(_) => render_scroll_area(
            tree,
            node,
            ctx,
            layout,
            rect.unwrap_or_else(fallback_rect),
            layouts,
            cache,
            stats,
        )?,
        // #274: `Table`/`TableSection`/`TableCell` are plain flex
        // containers with no chrome of their own (same as `View`) — the
        // table's only visual cue beyond its children is the per-row
        // border rule `render_table_row` paints.
        NodeKind::Table(_) | NodeKind::TableSection(_) | NodeKind::TableCell(_) => render_view(
            tree,
            node,
            ctx,
            layout,
            rect.unwrap_or_else(fallback_rect),
            layouts,
            cache,
            stats,
        )?,
        NodeKind::TableRow(_) => render_table_row(
            tree,
            node,
            ctx,
            layout,
            rect.unwrap_or_else(fallback_rect),
            layouts,
            cache,
            stats,
        )?,
        NodeKind::Text(t) => {
            let rect = rect.unwrap_or_else(fallback_rect);
            if t.variant == TextVariant::Label && t.for_id.is_some() {
                // The referenced control may change outside this Text subtree.
                stats.saw_custom = true;
                if let Some(target) =
                    mikui_core::components::label::associated_control(tree, node.id)
                        .filter(|&id| layout.geometry.get(id).is_some())
                        .and_then(|id| tree.get(id))
                {
                    use mikui_runtime::{tree_access_semantics, AccessRole};
                    let semantics = tree_access_semantics(tree, target);
                    // Editor labels retain their own hit until release. A press on
                    // a caption must never enter the caret/selection drag path.
                    let switch = matches!(&target.kind, NodeKind::Custom { type_name, .. } if type_name == "toggle");
                    if switch || matches!(semantics.role, AccessRole::Checkbox(_)) {
                        ctx.hits.push(HitTestEntry {
                            node: target.id,
                            rect,
                            action: None,
                            disabled: semantics.disabled,
                            corner_radii: CornerRadii::all(0.0),
                            clip_rect: None,
                            rounded_clip: None,
                            value_rect: None,
                            transform: None,
                        });
                    }
                }
            }
            if tree
                .presentation::<mikui_style::element::Shimmer>(node.id)
                .is_some()
            {
                // Animation time changes independently of the tree revision.
                stats.saw_custom = true;
            }
            render_text(node, t, ctx, rect, layout, layouts)
        }
        NodeKind::Button(button)
            if node.class.conversation()
                == Some(mikui_runtime::conversation::ConversationSlot::AttachmentTrigger) =>
        {
            conversation::trigger(
                ctx,
                node,
                button,
                rect.unwrap_or_else(fallback_rect),
                layouts,
            );
        }
        NodeKind::Button(b) => {
            // Loading chrome registers the spinner transform in the current scene.
            stats.saw_custom |= b
                .details
                .as_ref()
                .is_some_and(|details| details.loading.is_some());
            let rect = rect.unwrap_or_else(fallback_rect);
            let end = tree
                .presentation::<mikui_runtime::view_geometry::InlineEndContent>(node.id)
                .and_then(|end| node_rect(layout.geometry, end.child).map(|child| (*end, child)));
            render_button(
                node,
                b,
                ctx,
                layout.text_measure,
                rect,
                layouts,
                button_group::Edges::for_control(tree, node, layout.geometry),
                node.parent
                    .and_then(|p| layout.geometry.get(p))
                    .map(layout_rect_to_wgpu),
                end,
            );
            avatar::render_button_avatar(node, ctx, layout, layouts, b.disabled);
            if let Some((end, _)) = end {
                // The inline child shares Button's feedback and never owns a hit.
                stats.saw_custom = true;
                ctx.scene.push_clip(rect);
                if b.disabled {
                    ctx.scene.push_transform(NodeTransform {
                        pivot: rect.origin,
                        rotation: 0.0,
                        scale: 1.0,
                        opacity: DISABLED_CSS_ALPHA_FACTOR,
                    });
                }
                let hits = ctx.hits.len();
                let result = walk_children(
                    tree,
                    &[end.child],
                    ctx,
                    layout,
                    rect.origin.x,
                    layouts,
                    cache,
                    stats,
                );
                ctx.hits.truncate(hits);
                if b.disabled {
                    ctx.scene.pop_transform();
                }
                ctx.scene.pop_clip();
                result?;
            }
        }
        NodeKind::TextField(f) => {
            // #351: a focused field's caret visibility is the host's own
            // blink-timer phase (`ctx.caret_visible`), which never touches
            // `AppTree::subtree_revision` — without this, `walk_node_or_cached`
            // would freeze the caret at whatever phase it was in when this
            // subtree was first cached, the same hazard `render_scroll_area`
            // already guards against for live scroll offset (see its own
            // `stats.saw_custom = true` above). An unfocused field paints no
            // caret regardless of blink phase, so it's still safely cacheable.
            if !f.disabled && tree.focused_text_field() == Some(node.id) {
                stats.saw_custom = true;
            }
            render_text_field(
                tree,
                node,
                f,
                stats
                    .preedit
                    .as_ref()
                    .filter(|preedit| preedit.node == node.id),
                button_group::Edges::for_control(tree, node, layout.geometry),
                ctx,
                rect.unwrap_or_else(fallback_rect),
                layouts,
            )
        }
        NodeKind::Image(img) => {
            render_image(node, img, ctx, rect.unwrap_or_else(fallback_rect), layouts)
        }
        NodeKind::Icon(icon) => {
            icon::render_icon(node, icon, ctx, rect.unwrap_or_else(fallback_rect), layouts)
        }
        // A host-owned Toast viewport paints with the current controller
        // after the normal walk, so it contributes no in-flow primitives or hits.
        NodeKind::Custom { type_name, .. }
            if type_name == mikui_core::components::ToastViewport::TYPE_NAME => {}
        NodeKind::Custom { type_name, props }
            if type_name == "select" && mikui_core::components::select::is_list(props) =>
        {
            stats.saw_custom = true;
            select_list::trigger(
                node,
                props,
                ctx,
                rect.unwrap_or_else(fallback_rect),
                layouts,
            );
        }
        NodeKind::Custom { type_name, props }
            if type_name == mikui_core::components::context_menu::RICH_CONTEXT_TRIGGER =>
        {
            context_surface::paint(
                node,
                props,
                ctx,
                rect.unwrap_or_else(fallback_rect),
                layouts,
            );
        }
        NodeKind::Custom { type_name, props }
            if type_name == "disclosure_trigger" && props["composed"] == true =>
        {
            if let Some(button) = mikui_core::components::disclosure::button_presentation(props) {
                stats.saw_custom |= button
                    .details
                    .as_ref()
                    .is_some_and(|details| details.loading.is_some());
                render_button(
                    node,
                    &button,
                    ctx,
                    layout.text_measure,
                    rect.unwrap_or_else(fallback_rect),
                    layouts,
                    button_group::Edges::default(),
                    None,
                    None,
                );
            }
        }
        NodeKind::Custom { type_name, props } => {
            // Custom renderers may read state that lives outside the tree
            // (#229 — see the module docs): poison this subtree for caching
            // purposes regardless of what it does with its children below.
            #[cfg(not(test))]
            {
                stats.saw_custom = true;
            }
            #[cfg(test)]
            {
                // Only the closed diagnostic fixture installs the actual
                // stateless SeparatorRenderer and enables this per-cache
                // switch. Never infer production purity from a type name.
                if !(stats.probe_separator && type_name == "separator" && node.children.is_empty())
                {
                    stats.saw_custom = true;
                }
            }
            // Keep the full node rect for focus navigation and scroll-into-view
            // even when a scroll area clips or removes its hit-test entry.
            layouts.push(NodeLayout {
                node: node.id,
                rect: rect.unwrap_or_else(fallback_rect),
            });
            if type_name == mikui_core::components::menubar::TYPE_NAME {
                #[cfg(native_shell)]
                if let Some(owner) = stats.menubars {
                    let model = mikui_core::components::menubar::model(props);
                    let focus = (stats.logical_focus == Some(node.id))
                        .then(|| {
                            owner
                                .focus(stats.logical_focus)
                                .or_else(|| model.focus_target())
                        })
                        .flatten();
                    menubar::render_bar(
                        ctx,
                        node.id,
                        rect.unwrap_or_else(fallback_rect),
                        &model,
                        focus,
                    );
                    return Ok(());
                }
                // Ownerless walks (including WebGPU Canvas) have no built-in
                // Menubar. Still dispatch explicit custom and fallback renderers.
                if ctx.registry.renderer_for(type_name).is_none() {
                    return Ok(());
                }
            }
            let content_origin = layout.geometry.custom_content_origin(node.id);
            let inherited_colors =
                content_origin.map(|_| (ctx.current_foreground, ctx.current_background));
            // Keycaps use the medium face for every run, including separators.
            // Give the renderer the same face that measured this chord.
            let regular = ctx.slug_font_id;
            if matches!(type_name.as_str(), "kbd" | "kbd_group" | "toggle_button") {
                ctx.slug_font_id = layout
                    .text_measure
                    .text_faces()
                    .for_weight(FontWeight::Medium);
            }
            // A chart keeps its cursor for the focus it has, ringed or not.
            let hovered = ctx.hovered_node;
            if type_name == "chart"
                && stats.logical_focus == Some(node.id)
                && ctx.focused_node != Some(node.id)
            {
                ctx.hovered_node = Some(node.id);
            }
            let outcome = ctx
                .registry
                .render_custom_node(type_name, node, props, ctx)?;
            ctx.hovered_node = hovered;
            ctx.slug_font_id = regular;
            if let WgpuRenderOutcome::Floating {
                primitives_from,
                hits_from,
            } = outcome
            {
                if stats.floating_clip_depth > 0
                    && primitives_from < ctx.scene.primitives.len()
                    && hits_from < ctx.hits.len()
                {
                    stats.floating.push(FloatingPaint {
                        anchor: node.id,
                        primitives: ctx.scene.primitives.split_off(primitives_from),
                        hits: ctx.hits.split_off(hits_from),
                    });
                }
            }
            if matches!(outcome, WgpuRenderOutcome::RecurseChildren) {
                let content_x = if let Some(origin) = content_origin {
                    ctx.cursor_y = origin.y;
                    origin.x
                } else {
                    ctx.content_x
                };
                walk_children(
                    tree,
                    &node.children,
                    ctx,
                    layout,
                    content_x,
                    layouts,
                    cache,
                    stats,
                )?;
            }
            if let Some((foreground, background)) = inherited_colors {
                ctx.current_foreground = foreground;
                ctx.current_background = background;
            }
        }
    }
    Ok(())
}

fn is_invalid_field(tree: &AppTree, id: NodeId) -> bool {
    matches!(
        tree.field_slot(id),
        Some(mikui_runtime::FieldSlot::Field { invalid: true, .. })
    )
}

/// Whether `id` is inside an invalid `Field`, whose colour a control's own
/// text takes, as the reference's inherits `text-destructive`.
pub(crate) fn in_invalid_field(tree: &AppTree, id: NodeId) -> bool {
    std::iter::successors(tree.get(id).and_then(|node| node.parent), |&at| {
        tree.get(at).and_then(|node| node.parent)
    })
    .any(|at| is_invalid_field(tree, at))
}

/// Seeds [`WgpuRenderCtx::current_foreground`] for the whole walk (#589) —
/// the exact value [`walk_app_tree`]'s own `WgpuRenderCtx` construction uses
/// (`options.theme.body_style().color`), pulled out so
/// `crate::conformance`'s ancestor-aware snapshot builder seeds its own
/// ambient-foreground stack identically rather than re-deriving it by hand.
pub(crate) fn seed_ambient_foreground(theme: &WgpuTheme) -> Color {
    theme.body_style().color
}

/// Seeds [`WgpuRenderCtx::current_background`] for the whole walk (#589) —
/// the exact fallback [`walk_app_tree`]'s own `WgpuRenderCtx` construction
/// uses when the caller passes no [`WalkOptions::root_backdrop`] (`None`
/// falls back to `theme.tokens.surface`, forced opaque: nothing sits
/// further behind the root). Pulled out for the same reason as
/// [`seed_ambient_foreground`].
pub(crate) fn seed_ambient_background(theme: &WgpuTheme, root_backdrop: Option<Color>) -> Color {
    root_backdrop.unwrap_or(Color {
        a: 1.0,
        ..theme.tokens.surface
    })
}

/// `render_view`'s own `text-*` ambient-foreground cascade (#589), pulled
/// out so `crate::conformance`'s ancestor-aware snapshot builder can push
/// the same ambient update its own `View` nodes encounter, rather than a
/// second copy that could drift from this one. A `View` with no `text-*`
/// class of its own is fully transparent to foreground inheritance — its
/// children see straight through to whatever `inherited` already carries.
pub(crate) fn view_ambient_foreground(
    resolved: &ResolvedStyle,
    theme: &WgpuTheme,
    inherited: Color,
) -> Color {
    resolved
        .foreground
        .map_or(inherited, |role| color_role_foreground(role, theme))
}

/// `render_view`'s own `bg-*` ambient-background cascade (#589) — see
/// [`view_ambient_foreground`]'s doc for why this is pulled out. Only a
/// `View` that actually paints a background quad changes the ambient
/// backdrop its children (and any disabled descendant dimming against it)
/// see; one with no `style.background` is fully transparent.
pub(crate) fn view_ambient_background(
    resolved: &ResolvedStyle,
    theme: &WgpuTheme,
    inherited: Color,
    blend_space: BlendSpace,
) -> Color {
    match resolved.background {
        Some(role) => composite_over(color_role_fill(role, theme), inherited, blend_space),
        None => inherited,
    }
}

fn paint_automatic_tooltip(
    tree: &AppTree,
    ctx: &mut WgpuRenderCtx<'_>,
    measure: &WgpuLeafMeasure<'_>,
    viewport: Rect,
    focused: Option<NodeId>,
    dismissed: Option<NodeId>,
) {
    use mikui_core::{components::tooltip, geometry as geo};
    let Some((anchor_id, props, anchor)) = [ctx.hovered_node, focused]
        .into_iter()
        .flatten()
        .filter(|&id| Some(id) != dismissed)
        .find_map(|id| {
            let props = tooltip::for_trigger(tree, id)?;
            let anchor = ctx
                .hits
                .iter()
                .find(|hit| hit.node == id)?
                .visible_anchor(ctx.scene.viewport)?
                .intersect(viewport);
            (anchor.size.width > 0.0 && anchor.size.height > 0.0).then_some((id, props, anchor))
        })
    else {
        return;
    };
    let label = tooltip::content(props);
    let owner = tree
        .get(anchor_id)
        .and_then(|node| tooltip::automatic(tree, node.parent?))
        .map(|(_, tooltip, _)| tooltip);
    let mut props = props.clone();
    tooltip::write_anchor(
        &mut props,
        geo::Rect::new(
            geo::Point::new(
                anchor.origin.x - viewport.origin.x,
                anchor.origin.y - viewport.origin.y,
            ),
            geo::Size::new(anchor.size.width, anchor.size.height),
        ),
    );
    let style = TextStyle {
        font_size_px: 12.0,
        line_height_px: 16.0,
        align: TextAlign::Center,
        color: ctx.theme.tokens.surface,
        ..ctx.theme.body_style()
    };
    let width = measure
        .measure_sized_text(
            label,
            12.0,
            16.0,
            TextAlign::Center,
            None,
            FontWeight::Regular,
        )
        .size
        .width
        + 24.0;
    if props["content_width"].is_null() {
        props["content_width"] = serde_json::json!(width.min(viewport.size.width));
    }
    if props["content_height"].is_null() {
        props["content_height"] = serde_json::json!(28);
    }
    let placed = tooltip::rect(
        &props,
        geo::Point::default(),
        geo::Size::new(viewport.size.width, viewport.size.height),
    );
    let rect = Rect::new(
        Point::new(
            placed.origin.x + viewport.origin.x,
            placed.origin.y + viewport.origin.y,
        ),
        Size::new(placed.size.width, placed.size.height),
    );
    if let Some(owner) = owner {
        ctx.registry
            .painted_tooltips
            .borrow_mut()
            .push((owner, rect, ctx.scene.primitives.len()));
    }
    ctx.scene.quad(Quad {
        rect,
        fill: ctx.theme.tokens.body_foreground,
        corner_radii: CornerRadii::all(12.0),
        stroke: None,
    });
    crate::components::label(
        ctx.scene,
        Rect::new(
            Point::new(rect.origin.x, rect.origin.y + 6.0),
            Size::new(rect.size.width, 16.0),
        ),
        label,
        style,
    );
}

#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn view_disabled(tree: &AppTree, node: NodeId) -> bool {
    use mikui_runtime::view_geometry::ElementAttributes;
    tree.inherits_disabled(node)
        || tree
            .presentation::<ElementAttributes>(node)
            .is_some_and(|attributes| {
                attributes.0.iter().any(|(name, value)| {
                    *name == "aria-disabled" && value.eq_ignore_ascii_case("true")
                })
            })
}

#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn view_input_owner(tree: &AppTree, node: NodeId) -> Option<NodeId> {
    use mikui_core::components::{overlay, view_input::ViewInput};

    if !matches!(tree.get(node)?.kind, NodeKind::View(_)) || overlay::routed(tree, node) {
        return None;
    }
    let root = ViewInput::owner(tree, node, false)?;
    tree.binding::<ViewInput>(root)?
        .interactive
        .contains(&node)
        .then_some(root)
}

/// Insert a native input region before its children so the walker gives it
/// the same transforms, clips, and paint order. Canvas projects these Views
/// through its existing browser pointer adapter.
#[cfg(not(target_arch = "wasm32"))]
fn project_view_input_hit(
    tree: &AppTree,
    node: NodeId,
    rect: Rect,
    corner_radii: CornerRadii,
    hits: &mut Vec<HitTestEntry>,
) {
    use mikui_core::components::{
        overlay,
        view_input::{editor_target, PreservePointerFocus},
    };

    if rect.size.width <= 0.0 || rect.size.height <= 0.0 || overlay::routed(tree, node) {
        return;
    }
    let disabled = view_disabled(tree, node);
    let blocker = disabled && tree.presentation::<PreservePointerFocus>(node).is_some();
    if (blocker || view_input_owner(tree, node).is_some()) && editor_target(tree, node).is_none() {
        hits.push(HitTestEntry {
            node,
            rect,
            action: None,
            disabled,
            corner_radii,
            clip_rect: None,
            rounded_clip: None,
            value_rect: None,
            transform: None,
        });
    }
}

#[allow(clippy::too_many_arguments)] // #287 added `layout`/`rect`; every argument is load-bearing walk state, same escape hatch as `components::button`.
fn render_view(
    tree: &AppTree,
    node: &mikui_runtime::Node,
    ctx: &mut WgpuRenderCtx<'_>,
    layout: &WalkLayout<'_>,
    rect: Rect,
    layouts: &mut Vec<NodeLayout>,
    cache: Option<&mut WalkCache>,
    stats: &mut WalkTraversal<'_>,
) -> Result<(), MikuiError> {
    let style = &node.resolved;

    let first_primitive = ctx.scene.primitives.len();
    let surface = tree.presentation::<mikui_style::element::Surface>(node.id);
    fixed_layers::project_view_hit(
        tree,
        node.id,
        rect,
        surface.map_or(0.0, |surface| surface.radius),
        ctx.hits,
    );
    let radius = surface.map_or_else(
        || {
            if style.rounded_lg && style.background.is_some() {
                ctx.theme.card().corner_radius
            } else {
                0.0
            }
        },
        |surface| surface.radius,
    );
    let radii = surface
        .and_then(|_| tree.presentation::<mikui_style::element::InlineRadii>(node.id))
        .map_or_else(
            || CornerRadii::all(radius),
            |r| {
                let (left, right) = if tree.direction(node.id) == mikui_runtime::Direction::Rtl {
                    (r.end, r.start)
                } else {
                    (r.start, r.end)
                };
                CornerRadii {
                    top_left: left,
                    bottom_left: left,
                    top_right: right,
                    bottom_right: right,
                }
            },
        );
    #[cfg(not(target_arch = "wasm32"))]
    project_view_input_hit(tree, node.id, rect, radii, ctx.hits);
    // What the view's contents are painted on, when it paints a surface.
    let mut surface_backdrop = None;
    if let Some(surface) = surface {
        let ring = tree
            .presentation::<mikui_style::element::HoverRing>(node.id)
            .filter(|_| ctx.hovered_node == Some(node.id) && !tree.inherits_disabled(node.id))
            .map(|ring| &ring.0);
        if let Some(outline) = ring
            .or_else(|| tree.presentation::<mikui_style::element::Outline>(node.id))
            .filter(|o| o.width > 0.0)
        {
            let outer = |r: f32| r + outline.width;
            ctx.scene.quad(Quad {
                rect: rect.expand(outline.width),
                fill: crate::components::halo_color(
                    preformatted::color(outline.color, ctx.theme),
                    ctx.current_background,
                    ctx.blend_space,
                ),
                corner_radii: CornerRadii {
                    top_left: outer(radii.top_left),
                    bottom_left: outer(radii.bottom_left),
                    top_right: outer(radii.top_right),
                    bottom_right: outer(radii.bottom_right),
                },
                stroke: None,
            });
        }
        let hover = tree
            .presentation::<mikui_style::element::HoverFill>(node.id)
            .filter(|_| crate::components::hover::within(tree, ctx.hovered_node, node.id));
        let expanded = tree
            .presentation::<mikui_style::element::ExpandedFill>(node.id)
            .filter(|_| mikui_core::components::overlay::expanded(tree, node.id));
        let paint = expanded
            .map(|fill| fill.0)
            .or_else(|| hover.map(|fill| fill.0))
            .unwrap_or(surface.fill);
        let fill = preformatted::color(paint, ctx.theme);
        surface_backdrop = Some(crate::theme::srgb_over(fill, ctx.current_background));
        ctx.scene.quad(Quad {
            rect,
            fill: crate::theme::css_neutral_fill(fill, ctx.current_background, ctx.blend_space),
            corner_radii: radii,
            stroke: surface.stroke.map(|(color, width)| crate::types::Stroke {
                color: crate::theme::stroke_for_blend_space(
                    preformatted::color(color, ctx.theme),
                    fill,
                    ctx.current_background,
                    ctx.blend_space,
                ),
                width,
            }),
        });
    }
    if let Some(under) = crate::components::choice_card::field_option(ctx, node, rect) {
        surface_backdrop = Some(under);
    }
    conversation::container(ctx, node, layout, rect);
    let bubble = conversation::bubble_chrome(ctx, node, rect);
    crate::components::accordion::container(ctx, node, rect);
    let alert_media = node
        .class
        .raw()
        .split_whitespace()
        .any(|token| token == "alert-dialog-media");
    let destructive_media = alert_media
        && node
            .class
            .raw()
            .split_whitespace()
            .any(|token| token == "alert-dialog-media-destructive");
    if alert_media {
        ctx.scene.quad(Quad {
            rect,
            fill: if destructive_media {
                ctx.theme.tokens.destructive.multiply_alpha(0.10)
            } else {
                ctx.theme.tokens.muted
            },
            corner_radii: CornerRadii::all(mikui_style::modal::ALERT_DIALOG.media_radius),
            stroke: None,
        });
    }
    let group = mikui_core::components::input_group::is_group(node);

    // `bg-card` (today the only class that sets `ResolvedStyle::background`)
    // paints a themed quad behind the container's children — previously
    // this role was parsed but never consumed, so the class had no visual
    // effect on wgpu (issue #205). `rect` is already final by the time
    // this runs (#287 computes it in the upfront layout pass), so unlike
    // the pre-#287 placeholder-then-patch dance, the quad can be pushed
    // once, in its final paint-order position (behind the children below).
    if let Some(role) = style.background {
        let fill = color_role_fill(role, ctx.theme);
        let card = ctx.theme.card();
        let corner_radius = if style.rounded_lg {
            card.corner_radius
        } else {
            0.0
        };
        let stroke = if style.border {
            Some(Stroke {
                // #1240: solved against this card's own fill on this target.
                color: crate::theme::stroke_for_blend_space(
                    card.stroke,
                    fill,
                    ctx.current_background,
                    ctx.blend_space,
                ),
                width: card.stroke_width,
            })
        } else {
            None
        };
        // A card's footer has a translucent fill: solve it as CSS composites.
        let fill = if card_footer(node) {
            crate::theme::css_neutral_fill(fill, ctx.current_background, ctx.blend_space)
        } else {
            fill
        };
        ctx.scene.primitives.push(Primitive::Quad(Quad {
            rect,
            fill,
            corner_radii: CornerRadii::all(corner_radius),
            stroke,
        }));
    }

    if let Some(border) = tree.presentation::<mikui_style::element::DashedBorder>(node.id) {
        dashed_border::paint(
            ctx,
            rect,
            border.radius,
            border.width,
            preformatted::color(border.color, ctx.theme),
        );
    }

    // `text-*` on a container (e.g. the showcase's `bg-card
    // text-card-foreground` card) must cascade to descendant `Text` nodes
    // that set no color of their own — the same inheritance `mikui-web`
    // gets for free from CSS.
    let saved_foreground = ctx.current_foreground;
    ctx.current_foreground = if let Some(color) = tree
        .presentation::<mikui_style::element::HoverForeground>(node.id)
        .filter(|_| crate::components::hover::within(tree, ctx.hovered_node, node.id))
    {
        preformatted::color(color.0, ctx.theme)
    } else if let Some(color) = tree.presentation::<mikui_style::element::Foreground>(node.id) {
        // A translucent one is composited as CSS does.
        let ground = surface_backdrop.unwrap_or(ctx.current_background);
        crate::theme::srgb_over(preformatted::color(color.0, ctx.theme), ground)
    } else if destructive_media {
        ctx.theme.tokens.destructive
    } else if let Some((_, foreground)) = bubble {
        foreground
    } else {
        // An invalid `Field` colours what has no colour of its own.
        let inherited = if is_invalid_field(tree, node.id) {
            ctx.theme.tokens.destructive
        } else {
            ctx.current_foreground
        };
        view_ambient_foreground(style, ctx.theme, inherited)
    };

    // #506 review round 5: a disabled `Button` inside a `bg-*` `View`
    // dims toward that fill, same reasoning as `render_card` above — only
    // a `View` that actually painted a background quad changes it; one
    // with no `style.background` is fully transparent, so its children
    // see straight through to whatever's already inherited.
    let saved_background = ctx.current_background;
    ctx.current_background = bubble.map_or_else(
        || {
            if let Some(role) = style.background.filter(|_| card_footer(node)) {
                return crate::theme::srgb_over(color_role_fill(role, ctx.theme), saved_background);
            }
            view_ambient_background(
                style,
                ctx.theme,
                surface_backdrop.unwrap_or(ctx.current_background),
                ctx.blend_space,
            )
        },
        |(fill, _)| fill,
    );

    // A View paints no directional border yet; a card's footer has its top
    // line, on its own fill.
    if card_footer(node) {
        render_text_borders(ctx, style, rect);
    }

    if group {
        if let Some(background) = input_group::chrome(ctx, node, rect) {
            ctx.current_background = background;
        }
    }

    // Paint the focused segment last so adjacent fills cannot cover its
    // ring. Focus traversal still follows the tree. Cache the whole group,
    // since sibling changes affect a child's chrome without revising it.
    let grouped = matches!(&node.kind, NodeKind::View(p) if p.button_group.is_some());
    let mut paint_order;
    let mut children = node.children.as_slice();
    if grouped {
        if let Some(index) = ctx.focused_node.and_then(|id| {
            children
                .iter()
                .position(|&child| mikui_core::components::overlay::contains(tree, child, id))
        }) {
            paint_order = children.to_vec();
            paint_order[index..].rotate_left(1);
            children = &paint_order;
        }
    }
    let attachment_group = conversation::is_attachment_group(node);
    let clip = attachment_group
        || tree
            .presentation::<mikui_runtime::view_geometry::ViewGeometry>(node.id)
            .is_some_and(|geometry| geometry.clip);
    let first_hit = ctx.hits.len();
    if clip {
        ctx.scene.push_clip(rect);
    }
    let walked = walk_children(
        tree,
        children,
        ctx,
        layout,
        rect.origin.x,
        layouts,
        if grouped || group || clip {
            None
        } else {
            cache
        },
        stats,
    );
    if select_list::is_item(node) && walked.is_ok() {
        select_list::check_mark(tree, node, ctx, rect, layouts);
    }
    if clip {
        ctx.scene.pop_clip();
        if !attachment_group {
            for hit in &mut ctx.hits[first_hit..] {
                hit.clip_rect = Some(hit.clip_rect.map_or(rect, |inner| rect.intersect(inner)));
            }
        }
    }
    if attachment_group {
        conversation::finish_attachment_group(ctx, node, rect, first_hit);
    }
    walked?;

    // A popup can receive focus while none of its actions is active.
    // The focus ring belongs on the interactive descendants. The highlight of
    // a Select's item says where the focus is.
    if ctx.focused_node == Some(node.id)
        && !select_list::is_item(node)
        && !mikui_core::components::overlay::anchored(tree, node.id)
        && mikui_core::components::view_input::ViewInput::interactive(tree, node.id)
    {
        let radius = surface.map_or(0.0, |surface| surface.radius);
        match data_slot(tree, node.id) {
            Some("item" | "pagination-link" | "questionnaire-choice") => {
                let target = (node.id, rect, radius);
                control_focus_ring(
                    ctx,
                    tree,
                    node.id,
                    target,
                    first_primitive,
                    saved_background,
                );
            }
            // The ring goes round the circle, not the whole row.
            Some("radio-group-item") => {
                let circle = slot_below(tree, node.id, "radio-group-indicator");
                let circle = layouts.iter().find(|layout| Some(layout.node) == circle);
                let target = circle.map_or((node.id, rect, radius), |layout| {
                    (layout.node, layout.rect, layout.rect.size.height * 0.5)
                });
                control_focus_ring(
                    ctx,
                    tree,
                    node.id,
                    target,
                    first_primitive,
                    saved_background,
                );
                // An invalid one shows its error halo without focus too, so
                // its row takes a line of its own, clear of that halo.
                if attribute(tree, node.id, "aria-invalid") == Some("true") {
                    emit_offset_outline(ctx.scene, rect, radius, ctx.theme.tokens.primary_ring);
                }
            }
            _ => emit_inset_focus_ring(ctx.scene, rect, radius, ctx.theme.tokens.primary_ring),
        }
    }

    ctx.current_foreground = saved_foreground;
    ctx.current_background = saved_background;

    layouts.push(NodeLayout {
        node: node.id,
        rect,
    });

    Ok(())
}

/// An authored attribute of `node`.
fn attribute<'t>(tree: &'t AppTree, node: NodeId, name: &str) -> Option<&'t str> {
    tree.presentation::<mikui_runtime::view_geometry::ElementAttributes>(node)?
        .0
        .iter()
        .find_map(|(key, value)| (*key == name).then_some(value.as_str()))
}

fn data_slot(tree: &AppTree, node: NodeId) -> Option<&str> {
    attribute(tree, node, "data-slot")
}

/// The descendant of `node` with the slot `slot`.
fn slot_below(tree: &AppTree, node: NodeId, slot: &str) -> Option<NodeId> {
    tree.get(node)?.children.iter().find_map(|&child| {
        if data_slot(tree, child) == Some(slot) {
            Some(child)
        } else {
            slot_below(tree, child, slot)
        }
    })
}

/// The part of the canvas that the open clips of `scene` leave, `None` without
/// one.
fn open_clip(scene: &Scene) -> Option<Rect> {
    let mut clips: Vec<Rect> = Vec::new();
    for primitive in &scene.primitives {
        match primitive {
            Primitive::PushClip(clip) | Primitive::PushClipRounded(clip, _) => {
                clips.push(clips.last().map_or(*clip, |open| open.intersect(*clip)));
            }
            // A selection pass ends with a `PopClip` too.
            Primitive::PushSelectionPass(..) => {
                clips.push(
                    clips
                        .last()
                        .copied()
                        .unwrap_or(Rect::new(Point::new(0.0, 0.0), scene.viewport)),
                );
            }
            Primitive::PopClip => {
                clips.pop();
            }
            _ => {}
        }
    }
    clips.pop()
}

/// Whether `clip` would cut a part of `outer`.
fn cuts(clip: Rect, outer: Rect) -> bool {
    const SLACK: f32 = 0.01;
    outer.origin.x < clip.origin.x - SLACK
        || outer.origin.y < clip.origin.y - SLACK
        || outer.width_end() > clip.width_end() + SLACK
        || outer.height_end() > clip.height_end() + SLACK
}

/// Whether an open clip of `scene` would cut a part of `outer`.
fn clip_cuts(scene: &Scene, outer: Rect) -> bool {
    open_clip(scene).is_some_and(|clip| cuts(clip, outer))
}

/// A 2 px line 3 px outside `rect`, as `outline-offset: 3px` places it; inside
/// the box where a clip or the edge of the canvas would cut it.
fn emit_offset_outline(scene: &mut Scene, rect: Rect, radius: f32, color: Color) {
    const OFFSET: f32 = crate::components::FOCUS_RING_HALO_WIDTH_PX;
    const WIDTH: f32 = 2.0;
    let outer = rect.expand(OFFSET + WIDTH);
    let canvas = Rect::new(Point::new(0.0, 0.0), scene.viewport);
    if cuts(canvas, outer) || clip_cuts(scene, outer) {
        emit_inset_focus_ring(scene, rect, radius, color);
        return;
    }
    // Square corners stay square, as in a browser.
    let (rect, radius) = (
        rect.expand(OFFSET + WIDTH),
        if radius > 0.0 {
            radius + OFFSET + WIDTH
        } else {
            0.0
        },
    );
    scene.quad(Quad {
        rect,
        fill: Color::TRANSPARENT,
        corner_radii: CornerRadii::all(radius),
        stroke: Some(Stroke {
            color,
            width: WIDTH,
        }),
    });
}

/// The ring of a control made of views: a border in the ring colour and the
/// halo outside it, over `outside`; an invalid one takes the destructive
/// colour. Where an ancestor's clip would cut the halo, a line of the halo
/// colour inside the box takes the place of both. `target` is the part that
/// carries the ring, with its box and radius; the control's own paint starts at
/// `first_primitive`.
fn control_focus_ring(
    ctx: &mut WgpuRenderCtx<'_>,
    tree: &AppTree,
    node: NodeId,
    (target, rect, radius): (NodeId, Rect, f32),
    first_primitive: usize,
    outside: Color,
) {
    let tokens = &ctx.theme.tokens;
    let invalid = attribute(tree, node, "aria-invalid") == Some("true");
    let (ring, alpha) = if invalid {
        (tokens.destructive, tokens.input_invalid_focus_ring_alpha)
    } else {
        (tokens.primary_ring, FOCUS_RING_HALO_ALPHA)
    };
    // A checked invalid radio keeps its primary line, as in the reference.
    let line = if invalid
        && data_slot(tree, node) == Some("radio-group-item")
        && attribute(tree, node, "aria-checked") == Some("true")
    {
        tokens.primary
    } else {
        ring
    };
    let halo = ring.multiply_alpha(alpha);
    let outer = rect.expand(crate::components::FOCUS_RING_HALO_WIDTH_PX);
    if clip_cuts(ctx.scene, outer) {
        let color = crate::components::halo_color(halo, ctx.current_background, ctx.blend_space);
        emit_inset_focus_ring(ctx.scene, rect, radius, color);
        return;
    }
    // The ring's line replaces the idle border: at a fractional position both
    // would cover a part of the same pixels.
    let own = &mut ctx.scene.primitives[first_primitive..];
    let idle = own.iter_mut().find_map(|p| match p {
        Primitive::Quad(quad) if quad.rect == rect && quad.stroke.is_some() => Some(quad),
        _ => None,
    });
    if let Some(quad) = idle {
        quad.stroke = None;
    }
    ctx.scene.quad(Quad {
        rect,
        fill: Color::TRANSPARENT,
        corner_radii: CornerRadii::all(radius),
        stroke: Some(Stroke {
            color: line,
            width: 1.0,
        }),
    });
    // An invalid radio shows its halo without focus too.
    let shown = tree
        .presentation::<mikui_style::element::Outline>(target)
        .is_some();
    if invalid && shown {
        return;
    }
    let color = crate::components::halo_color(halo, outside, ctx.blend_space);
    crate::components::emit_focus_ring_with_radii(ctx.scene, rect, CornerRadii::all(radius), color);
}

/// `render_card`'s own unconditional ambient-foreground cascade (#589),
/// pulled out the same way [`view_ambient_foreground`] is — unlike a
/// `View`, a `Card` always resolves its children's inherited foreground
/// (defaulting to `theme.tokens.surface_foreground` with no `text-*` class
/// of its own), never passing the parent's `inherited` value straight
/// through.
pub(crate) fn card_ambient_foreground(resolved: &ResolvedStyle, theme: &WgpuTheme) -> Color {
    resolved
        .foreground
        .map_or(theme.tokens.surface_foreground, |role| {
            color_role_foreground(role, theme)
        })
}

/// `render_card`'s own unconditional ambient-background cascade (#589) —
/// see [`card_ambient_foreground`]'s doc. A `Card` always paints some fill
/// color, so (unlike [`view_ambient_background`]) this has no
/// "transparent, pass `inherited` straight through" branch. `fill` and
/// `shadow` are the caller's own already-resolved values — ordinarily
/// [`WgpuTheme::card_elevated`]'s idle `fill`/`shadow`, but (#382)
/// [`resolve_card_colors`]'s hover override may replace `fill` per-node
/// (never `shadow` — see its own doc) — so this takes both resolved values
/// directly rather than re-deriving them from `theme` itself, the same
/// "thread the real value through" shape [`resolve_button_colors`]'s own
/// `blend_space`/`backdrop` parameters already follow.
///
/// #533 review (both comments): `card_elevated()` paints its own
/// `shadow`(s) underneath `card_fill` (see [`crate::components::card`]),
/// so they really are part of what a translucent `card_fill` lets show
/// through — omitting them entirely, as this function did before, means a
/// disabled descendant's dimmed colors (and anything else that reads
/// [`WgpuRenderCtx::current_background`]) silently assume a lighter/
/// unshadowed ambient than what's really behind them.
///
/// Folds both `card_elevated()` shadow layers into `inherited` as flat,
/// full-coverage composites — the same shape `card_fill` itself already
/// gets — before compositing `card_fill` on top. This is a deliberate
/// **approximation**, not an exact fix: a real drop shadow is a blurred,
/// offset, spatially-varying effect (strongest in a thin band near the
/// card's edge, fading to ~nothing well inside the interior), while this
/// function returns one `Color` for the WHOLE subtree, inherited uniformly
/// by every descendant regardless of where in the card it actually sits —
/// the same single-scalar-ambient shape [`view_ambient_background`] and
/// every other `*_ambient_background` helper here share, which has no hook
/// to re-derive per descendant position. A *correct*, per-position fix
/// would need to thread each descendant's own rect (relative to the card's)
/// down to wherever it resolves its own backdrop — architecturally a much
/// larger change than #533's own border-blend-space scope, not attempted
/// here (no caller of this function, or of
/// [`WgpuRenderCtx::current_background`] generally, carries a descendant's
/// position at the point the ambient value is set — `render_card` computes
/// this once, before `walk_children` even begins, so no child's rect exists
/// yet to scale by). The native windowed path doesn't share this
/// limitation at all: its offscreen-layer compositor (#533) snapshots real
/// rendered pixels, shadow included, at the real descendant's real
/// position, every time — see `render::disabled_layer`'s own doc.
///
/// #533 review round 7: a shadow layer's own `color.a` is never what
/// actually paints — `render::shadow::tessellate_shadow` scales every
/// shadow's alpha by a flat `0.6` blur-opacity fudge before it reaches the
/// GPU (`render::shadow`'s own `effective_alpha = shadow.color.a * 0.6`
/// doc, `components::shadow::emit_shadow`'s original fudge, preserved
/// verbatim through every later rewrite — `theme.rs`'s
/// `elevation_shadow_color` already has to *undo* this exact factor for
/// its own, unrelated reason). This function folded `layer.color` in at
/// its raw, pre-fudge alpha, so it predicted a strictly *darker* ambient
/// than what the renderer actually paints underneath the card — the
/// review's own worked example measured this as a disabled black
/// descendant resolving to 0.4525 here against the renderer's real 0.4709.
/// Scaling each layer's alpha by the same `0.6` before compositing is what
/// fixes it; see this function's own tests for the exact match this gives
/// against the review's worked example.
///
/// Folds both `card_elevated()` shadow layers into `inherited` as flat,
/// full-coverage composites — the same shape `card_fill` itself already
/// gets — before compositing `card_fill` on top. This is a deliberate
/// **approximation**, not an exact fix: a real drop shadow is a blurred,
/// offset, spatially-varying effect (strongest in a thin band near the
/// card's edge, fading to ~nothing well inside the interior), while this
/// function returns one `Color` for the WHOLE subtree, inherited uniformly
/// by every descendant regardless of where in the card it actually sits —
/// the same single-scalar-ambient shape [`view_ambient_background`] and
/// every other `*_ambient_background` helper here share, which has no hook
/// to re-derive per descendant position. A *correct*, per-position fix
/// would need to thread each descendant's own rect (relative to the card's)
/// down to wherever it resolves its own backdrop — architecturally a much
/// larger change than #533's own border-blend-space scope, not attempted
/// here (no caller of this function, or of
/// [`WgpuRenderCtx::current_background`] generally, carries a descendant's
/// position at the point the ambient value is set — `render_card` computes
/// this once, before `walk_children` even begins, so no child's rect exists
/// yet to scale by). The native windowed path doesn't share this
/// limitation at all: its offscreen-layer compositor (#533) snapshots real
/// rendered pixels, shadow included, at the real descendant's real
/// position, every time — see `render::disabled_layer`'s own doc.
///
/// Verified against the #533 review's own worked example
/// (`card_ambient_background_matches_the_533_review_worked_example_exactly`,
/// below): a 50%-opaque white `card_fill` over a white page, with this
/// theme's real `card_shadow` tokens (two layers, black at 0.1 alpha
/// each), makes a disabled opaque-black descendant resolve to exactly
/// 0.4709 (the review's own figure) once the `0.6` blur-opacity fudge
/// above is applied — not merely close to it. (#1270: the Card's tokens now
/// pre-divide by that fudge so the painter paints the CSS alpha; the same
/// example resolves to 0.4525, still exactly what this fold predicts.) That this flat-fold
/// approximation lands *exactly* on the review's figure for this specific
/// worked example, despite the real per-position spatial variation this
/// function's own doc above says it can't model, is not a contradiction:
/// the round 7 review's own figure was itself derived under the same
/// "uniform full-coverage shadow under the whole card" assumption this
/// function makes (its repro explicitly treats the shadow as full-strength
/// everywhere under the card, the same simplification), so the two match
/// bit-for-bit once the only remaining discrepancy — the missing `0.6`
/// fudge, a flat scalar bug independent of position — is fixed. A truly
/// per-position-accurate figure (sampling where the review's example
/// textually describes, near the card's edge) would still differ from
/// both; that gap is the architectural limitation the doc above already
/// discloses, unrelated to and not closed by this round's fix.
pub(crate) fn card_ambient_background(
    fill: Color,
    shadow: Option<[ShadowStyle; 2]>,
    inherited: Color,
    blend_space: BlendSpace,
) -> Color {
    let mut background = inherited;
    if let Some(shadows) = shadow {
        for layer in shadows {
            // #533 review round 7: `render::shadow`'s own blur-opacity
            // fudge, applied here so this prediction matches what the
            // renderer actually paints — see this function's own doc.
            let effective_color = layer.color.multiply_alpha(0.6);
            background = composite_over(effective_color, background, blend_space);
        }
    }
    composite_over(fill, background, blend_space)
}

/// A [`mikui_runtime::NodeKind::Card`]'s hover-aware fill/stroke +
/// ambient-foreground resolution (#382) — the `Card` twin of
/// [`resolve_button_colors`], and the one source of truth [`render_card`]
/// and `crate::conformance`'s snapshot builder both call, following the
/// same #589 "no second copy that could drift" discipline.
///
/// Unlike a `Button`, a `Card` has no `active_*` fallback look of its own
/// (there is no "pressed" or built-in "hovered" `Card` chrome) — so a
/// `hover:` class override is the *only* thing hovering a `Card` can ever
/// change. `hovered` with no override declared (`resolved.hover_colors()`
/// returning `None`) therefore just reproduces the idle
/// [`WgpuTheme::card_elevated`] fill and [`card_ambient_foreground`]'s own
/// foreground untouched — `WgpuApp::update_hovered_node`'s widened filter
/// (#382) already only ever reports a `Card` as hovered when its
/// `ResolvedStyle::hover` is `Some`, so a real render never actually
/// observes that no-op case, but `conformance.rs`'s headless snapshot
/// builder has no such filter of its own (see
/// [`crate::conformance::ConformanceInteractionState`]'s own doc), so it's
/// handled here regardless of caller. `StateStyle` carries no border role
/// (same as `active:`/`disabled:` on a `Button`), so the stroke stays the
/// idle `card_elevated` stroke either way.
pub(crate) fn resolve_card_colors(
    theme: &WgpuTheme,
    resolved: &ResolvedStyle,
    hovered: bool,
    backdrop: Color,
    blend_space: BlendSpace,
) -> (CardStyle, Color) {
    let mut style = theme.card_elevated();
    // #1270: the shadow's CSS alpha, solved for this target's blend space.
    style.shadow = style
        .shadow
        .map(|layers| crate::theme::card_shadow_for_blend_space(layers, backdrop, blend_space));
    let (bg_role, fg_role) = hovered
        .then(|| resolved.hover_colors())
        .flatten()
        .unwrap_or((None, None));
    let fill = bg_role.map_or(style.fill, |role| color_role_fill(role, theme));
    let foreground = fg_role.map_or_else(
        || card_ambient_foreground(resolved, theme),
        |role| color_role_foreground(role, theme),
    );
    (CardStyle { fill, ..style }, foreground)
}

/// Renders [`mikui_runtime::NodeKind::TableRow`] (#274): the shadcn-
/// equivalent `<tr>` — a flex-row container (`crates/layout/src/flex.rs`'s
/// `direction()` treats this `NodeKind` as row-direction intrinsically, no
/// `flex` class needed on the node itself) that always paints a themed
/// bottom border rule, `mikui-graphics`'s own native cue for row separation. Unlike
/// `Card`/`ScrollArea`, `Table` "had no prior `mikui-graphics`-local existence
/// at all" (see [`mikui_runtime::NodeKind::Table`]'s doc comment) — there
/// is no pre-existing `components::table` chrome function to call into, so
/// this pushes a single hairline [`Quad`] directly, the same primitive
/// [`render_view`]'s own `bg-card` escape hatch already pushes for a
/// background fill.
///
/// Real shadcn/CSS drops the border on `tbody tr:last-child`/`tfoot`'s
/// last row; this backend paints every row's border uniformly regardless
/// of position — ADR 0015 point 6's "some backend-native visual cue, not
/// pixel parity" bar doesn't ask for the extra last-row bookkeeping a
/// section-aware exception would cost, and a uniform grid of rules reads
/// at least as clearly as a table.
#[allow(clippy::too_many_arguments)] // mirrors `render_card`'s own escape hatch.
fn render_table_row(
    tree: &AppTree,
    node: &mikui_runtime::Node,
    ctx: &mut WgpuRenderCtx<'_>,
    layout: &WalkLayout<'_>,
    rect: Rect,
    layouts: &mut Vec<NodeLayout>,
    cache: Option<&mut WalkCache>,
    stats: &mut WalkTraversal<'_>,
) -> Result<(), MikuiError> {
    let style = &node.resolved;

    let background = style.background.or_else(|| {
        mikui_core::components::checkbox::table_row_selected(tree, node.id)
            .then_some(mikui_runtime::ColorRole::Muted)
    });
    if let Some(role) = background {
        let fill = color_role_fill(role, ctx.theme);
        ctx.scene.primitives.push(Primitive::Quad(Quad {
            rect,
            fill,
            corner_radii: CornerRadii::all(0.0),
            stroke: None,
        }));
    }

    let saved_foreground = ctx.current_foreground;
    if let Some(role) = style.foreground {
        ctx.current_foreground = color_role_foreground(role, ctx.theme);
    }
    let saved_background = ctx.current_background;
    if let Some(role) = background {
        let fill = color_role_fill(role, ctx.theme);
        ctx.current_background = composite_over(fill, ctx.current_background, ctx.blend_space);
    }

    walk_children(
        tree,
        &node.children,
        ctx,
        layout,
        rect.origin.x,
        layouts,
        cache,
        stats,
    )?;

    ctx.current_foreground = saved_foreground;
    ctx.current_background = saved_background;

    let hairline = ctx.theme.tokens.spacing.stroke_width_hairline;
    ctx.scene.primitives.push(Primitive::Quad(Quad {
        rect: Rect::new(
            Point::new(rect.origin.x, rect.origin.y + rect.size.height - hairline),
            Size::new(rect.size.width, hairline),
        ),
        fill: crate::theme::stroke_for_blend_space(
            ctx.theme.card().stroke,
            Color::TRANSPARENT,
            ctx.current_background,
            ctx.blend_space,
        ),
        corner_radii: CornerRadii::all(0.0),
        stroke: None,
    }));

    layouts.push(NodeLayout {
        node: node.id,
        rect,
    });

    Ok(())
}

/// Renders [`mikui_runtime::NodeKind::Card`] (#270): `mikui-graphics` as a
/// *renderer of the contract's representation*, not the sole owner of the
/// card's existence — this calls [`crate::components::card`], the same
/// theme-driven chrome function `render_view`'s `bg-card` escape hatch
/// (#205) painted a plain `Quad` version of by hand (ADR 0015). The two
/// are not byte-for-byte identical: under this crate's own default `slug`
/// feature, `components::card` paints the anti-aliased vector-path lane
/// (#141) instead of a faceted `Quad`, so a `Card` node's pixels differ
/// from the pre-#270 `bg-card` View under that default. `mikui-web`/
/// `mikui-console` finally gain a real card too, which neither ever had.
/// Unlike `bg-card` on a `View` (opt-in, class-driven), a `Card` node
/// always paints its chrome — that's the whole point of a dedicated node
/// kind. #415: it resolves [`crate::theme::WgpuTheme::card_elevated`], not
/// plain [`crate::theme::WgpuTheme::card`], so it also always paints the
/// `shadow-sm`-equivalent elevation shadow real shadcn `Card` has — `bg-card`
/// and `components::card`'s other (list-row / inspector-row) callers stay
/// flat.
///
/// (#382) Also registers a [`HitTestEntry`] for the `Card` itself —
/// `mikui-graphics`'s paint walker previously hit-tested only `Button` and
/// `TextField`, so no other `NodeKind` could ever become
/// [`WalkOptions::hovered_node`] in the first place. The entry carries
/// `action: None` and `disabled: false` (a `Card` has no press action of
/// its own to fire — [`mikui_runtime::CardProps`] is empty — so it is a
/// hover-only, never-activating region, the same shape a `TextField`'s own
/// click-to-focus-only entry already is); no touch-target widening either,
/// since that's an activation-affordance concern a non-activating region
/// doesn't have. Pushed *before* [`walk_children`] below, so any
/// descendant's own hit entry (e.g. a `Button` nested inside this `Card`)
/// lands later in `ctx.hits` and — per [`HitTestEntry`]'s own "reverse
/// iteration handles overlap (topmost-wins)" doc — is checked first and
/// wins the hit test over this `Card`'s own entry wherever the two
/// overlap. This is the ancestor-semantics call #382 had to make: a `Card`
/// wrapping a `Button` never itself becomes the hovered/hit node at a
/// point the inner `Button` already claims, matching how paint order
/// already makes the `Button` the topmost *painted* thing there too.
#[allow(clippy::too_many_arguments)] // mirrors `render_view`'s own escape hatch.
fn render_card(
    tree: &AppTree,
    node: &mikui_runtime::Node,
    ctx: &mut WgpuRenderCtx<'_>,
    layout: &WalkLayout<'_>,
    rect: Rect,
    layouts: &mut Vec<NodeLayout>,
    cache: Option<&mut WalkCache>,
    stats: &mut WalkTraversal<'_>,
) -> Result<(), MikuiError> {
    // #415: the semantic `Card` node is shadcn's real `Card` component,
    // which always paints a `shadow-sm`-equivalent shadow — unlike
    // `components::card`'s other callers (list rows, inspector rows via
    // `theme.card()`), which stay flat.
    // #382: `resolve_card_colors` is the hover-aware twin of the plain
    // `ctx.theme.card_elevated()` this used to call directly — see its own
    // doc comment for why a `Card` with no `hover:` class reproduces the
    // exact same fill/foreground this always painted before.
    let hovered = ctx.hovered_node == Some(node.id);
    let composed = tree
        .presentation::<mikui_style::element::SectionSpacing>(node.id)
        .is_some();
    let (mut style, foreground) = resolve_card_colors(
        ctx.theme,
        &node.resolved,
        hovered,
        ctx.current_background,
        ctx.blend_space,
    );
    if composed {
        style.corner_radius = 12.0;
        style.shadow = None;
    }
    // #1240: the translucent `--border` is solved against the card's own
    // composited fill on this target, not left as the CSS alpha.
    let ambient = card_ambient_background(
        style.fill,
        style.shadow,
        ctx.current_background,
        ctx.blend_space,
    );
    style.stroke = crate::theme::stroke_for_blend_space(
        style.stroke,
        Color::TRANSPARENT,
        ambient,
        ctx.blend_space,
    );
    card(ctx.scene, rect, style);

    ctx.hits.push(HitTestEntry {
        rect,
        node: node.id,
        action: None,
        disabled: false,
        corner_radii: CornerRadii::all(style.corner_radius),
        clip_rect: None,
        rounded_clip: None,
        value_rect: None,
        transform: None,
    });

    // Children inherit the card's foreground the same way a `bg-card` View
    // cascades `text-card-foreground` to descendants that set no color of
    // their own (see `render_view`) — now the hover-aware value `foreground`
    // carries, rather than always `card_ambient_foreground` directly.
    let saved_foreground = ctx.current_foreground;
    ctx.current_foreground = foreground;

    // #506 review round 5: a disabled `Button` inside this `Card` dims
    // toward the card's own fill, not the page behind it — composited
    // over the *inherited* background rather than used raw, since
    // `card_fill` itself is translucent in the default dark theme (#506
    // review round 3's own lesson, one level up the tree). `style.fill`
    // (#382), not a re-derived `theme.tokens.card_fill`, so a hovered
    // `Card`'s own fill override is what a nested disabled `Button` dims
    // against too.
    let saved_background = ctx.current_background;
    ctx.current_background = ambient;

    let first_hit = ctx.hits.len();
    let radii = CornerRadii::all(style.corner_radius);
    if composed {
        ctx.scene.push_clip_rounded(rect, radii);
        stats.floating_clip_depth += 1;
    }
    let walked = walk_children(
        tree,
        &node.children,
        ctx,
        layout,
        rect.origin.x,
        layouts,
        cache,
        stats,
    );

    if composed {
        ctx.scene.pop_clip();
        stats.floating_clip_depth -= 1;
        for hit in &mut ctx.hits[first_hit..] {
            hit.clip_rect = Some(hit.clip_rect.map_or(rect, |inner| inner.intersect(rect)));
            if style.corner_radius > 0.0 {
                let clips = hit.rounded_clip.get_or_insert_with(Default::default);
                std::sync::Arc::make_mut(clips).push((rect, radii));
            }
        }
        if stats.floating_clip_depth == 0 {
            for floating in stats.floating.drain(..) {
                let anchor = ctx.hits[first_hit..]
                    .iter()
                    .find(|hit| hit.node == floating.anchor);
                if anchor.is_some_and(|hit| {
                    hit.visible_anchor(ctx.scene.viewport)
                        .is_some_and(|visible| trigger_visible(hit, visible))
                }) {
                    stats.marks.record(floating.anchor, true, ctx.scene);
                    ctx.scene.primitives.extend(floating.primitives);
                    ctx.hits.extend(floating.hits);
                }
            }
        }
    }
    walked?;

    ctx.current_foreground = saved_foreground;
    ctx.current_background = saved_background;

    layouts.push(NodeLayout {
        node: node.id,
        rect,
    });

    Ok(())
}

/// Width of the vertical scrollbar track `render_scroll_area` paints,
/// matching the `track_width` convention `components::scroll_area`'s own
/// tests use. `pub(crate)` (#335) so `app.rs` can recompute the exact same
/// track/thumb geometry (`components::scroll_area_regions`) for drag and
/// keyboard-paging hit-testing, rather than hard-coding its own copy of
/// this value.
pub(crate) const SCROLLBAR_TRACK_WIDTH_PX: f32 = 8.0;

/// Renders [`mikui_runtime::NodeKind::ScrollArea`] (#328): promoted from
/// this crate's wgpu-local `components::scroll_area`/`scrollbar` (#194)
/// into the shared contract, following the same promotion pattern
/// [`render_card`] proved. Paints the scrollbar chrome (track + a thumb
/// sized to the real content:viewport ratio, via a fresh
/// [`ScrollState`] built from this frame's own computed rects — no
/// retained offset yet) at the box's right edge, then walks children
/// through the ordinary flow unmodified.
///
/// (#505) Also paints a `rounded-md` bordered container — fill/stroke/
/// corner radius from [`WgpuTheme::scroll_area_container`] — before the
/// clip/children, matching shadcn's reference `ScrollArea` chrome (a
/// `rounded-[inherit]` border, previously missing entirely: this
/// function used to push only a hard rectangular [`Scene::push_clip`]
/// scope and never painted any box of its own).
///
/// Scope decision (#328): the offset is always `0.0` here — wheel/drag/
/// keyboard/gamepad input *on the promoted component* (the underlying
/// `ScrollState` already supports all four per #194) is not wired into
/// this crate's live `winit` event loop in this change; see the PR for
/// the tracking follow-up. A child taller than this box's own rect
/// simply draws past its bottom edge — this crate has no generic clip/
/// scissor primitive on [`Scene`] today (deferred alongside interactive
/// input), so for the common case of one root-level `ScrollArea` sized
/// to the whole window, the window's own render-target bounds are the
/// only clip, satisfying issue #328's "at minimum visibly overflow, never
/// overlap" bar.
///
/// (#390) Also paints a `ScrollbarStyle::focus_ring_color`-style inner ring
/// around the box, via [`emit_inset_focus_ring`], whenever `ctx.focused_node`
/// names this node — the real keyboard Tab-focus cycle now includes a
/// non-empty `ScrollArea` (`WgpuApp::focus_order`), so it needs its own
/// focus-visible affordance the same way a focused `Button` gets one.
/// Painted after `pop_clip`, same as the scrollbar chrome below, but
/// *inset* rather than outset like [`render_button`]'s ring (#390 review
/// round 2): a `ScrollArea` routinely fills its parent's clip region edge to
/// edge, and an outset ring painted there would fall entirely outside
/// whatever clip scope is active at this point — this `ScrollArea`'s own
/// `push_clip` scope has already closed, so what's left is either an
/// ancestor `ScrollArea`'s still-open, exactly-this-size clip, or (at the
/// top level) the canvas/window bounds — and get scissored away completely,
/// leaving Tab focus with no visible affordance at all even though keyboard
/// paging still targets this box correctly. Staying inside `rect` means the
/// ring is always inside whatever clip region admits `rect` itself.
/// `true` iff `a`/`b` are both `None`, or both `Some` of the *same*
/// `Arc` allocation (`Arc::ptr_eq`, not a deep `Vec` comparison) — the
/// memoization key `render_scroll_area`'s own hit-filter uses to avoid
/// rebuilding `HitTestEntry::rounded_clip`'s chain once per hit when
/// every hit in the batch shares the same incoming chain (the common
/// case: one `ScrollArea`, nothing nested splitting its hits onto
/// different chains).
fn same_rounded_clip_chain(a: &Option<RoundedClipChain>, b: &Option<RoundedClipChain>) -> bool {
    match (a, b) {
        (None, None) => true,
        (Some(a), Some(b)) => Arc::ptr_eq(a, b),
        _ => false,
    }
}

#[allow(clippy::too_many_arguments)] // mirrors `render_card`'s own escape hatch.
fn render_scroll_area(
    tree: &AppTree,
    node: &mikui_runtime::Node,
    ctx: &mut WgpuRenderCtx<'_>,
    layout: &WalkLayout<'_>,
    rect: Rect,
    layouts: &mut Vec<NodeLayout>,
    cache: Option<&mut WalkCache>,
    stats: &mut WalkTraversal<'_>,
) -> Result<(), MikuiError> {
    // #328: never cache this subtree, the same way a `Custom` node's
    // output poisons caching (see `walk_node_or_cached`'s doc comment) —
    // `WalkCache`'s key (`subtree_revision`, the node's own `rect`,
    // `foreground`) has no way to see a scroll-offset change, since a
    // `ScrollArea`'s *own* rect never moves; only its descendants'
    // (already-translated, by the time `layout` reaches here) rects do.
    // Without this, scrolling would hit the cache and keep replaying
    // whatever was painted at the previous offset.
    stats.saw_custom = true;

    // #341 round 3: `content_len` used to be re-derived here from
    // `layout`'s already-translated descendant rects, adding back only
    // *this* ScrollArea's own clamped offset to recover each descendant's
    // unscrolled bottom. That undoes exactly one shift — but a descendant
    // nested behind an inner `ScrollArea` too (two `ScrollArea`s deep) had
    // already been shifted by *both* that inner one's offset and this
    // one's, so adding back only this one's left the inner one's shift
    // applied, undercounting this (outer) ScrollArea's real content length
    // and starving or hiding its scrollbar. `apply_scroll_offsets` already
    // computes the correct value, from the untranslated layout, before any
    // `ScrollArea`'s shift lands on anything — read it back out instead of
    // re-deriving it from rects that may carry more than one shift.
    // #513 review round 8: this is the *one* computation of "the
    // ScrollArea's real content space" every consumer below reads —
    // `ScrollState`'s own viewport extent, the content clip, the divider
    // corner-clearance, the scrollbar track/thumb geometry, and the focus
    // ring's radius. None of them re-derives it separately from `rect`,
    // the container's corner radius, and the border width at its own call
    // site (rounds 3-7's recurring bug) — see [`ScrollAreaViewport`]'s own
    // doc comment.
    let hairline = ctx.theme.tokens.spacing.stroke_width_hairline;
    let viewport = ctx
        .scroll_viewports
        .get(&node.id)
        .copied()
        .unwrap_or_else(|| {
            ScrollAreaViewport::new(
                rect,
                ctx.theme.scroll_area_container().corner_radius,
                hairline,
            )
        });

    let offset = ctx.scroll_offsets.get(&node.id).copied().unwrap_or(0.0);
    let content_len = ctx
        .scroll_content_lens
        .get(&node.id)
        .copied()
        .unwrap_or(viewport.rect.size.height);
    let mut state = ScrollState::new(content_len, viewport.rect.size.height);
    state.scroll_to(offset);

    // #505: shadcn's reference `ScrollArea` is a `rounded-md` (8px)
    // bordered container — painted before children/clip, the same
    // paint-before-children order `render_card` uses for its own chrome,
    // so a transparent-fill box never covers anything this box's own
    // children paint on top of it.
    if tree
        .presentation::<mikui_runtime::view_geometry::Frameless>(node.id)
        .is_none()
    {
        let mut container = ctx.theme.scroll_area_container();
        container.stroke = crate::theme::stroke_for_blend_space(
            container.stroke,
            container.fill,
            ctx.current_background,
            ctx.blend_space,
        );
        card(ctx.scene, rect, container);
    }

    // #336: scissor every primitive this subtree emits to the ScrollArea's
    // own box — without this, a scrolled-past child simply paints past the
    // box's edge with nothing to stop it, overlapping whatever sits beside
    // or below the ScrollArea in the tree (harmless only for the
    // sole-root-spanning-ScrollArea case this crate shipped first, where
    // nothing else shares the window). The scrollbar chrome below is
    // painted *after* `pop_clip`, unclipped — it is always laid out inside
    // `rect` already, so the clip would be a no-op for it anyway.
    //
    // #513 review follow-up: clipped to `viewport.rect` (`rect` inset by
    // the border's own stroke width), not `rect` itself — `card`'s border
    // above paints entirely inside `rect` (see `tessellate_quad`/
    // `push_rounded_rect_fill_and_stroke`: the stroke is an inward band,
    // never centered on or outside the edge), so a bare `push_clip(rect)`
    // would let scrolled content paint straight over those border pixels
    // on the box's straight edges, same as a CSS `overflow: hidden` box
    // would clip to its own padding box (inside the border), never its
    // border box.
    // #511: rounded, not a plain rectangular scissor — `viewport.corner_
    // radius` is already the border-inset inner radius (`ScrollAreaViewport
    // ::new`'s own `(outer_corner_radius - border_width).max(0.0)`), so the
    // mask's corners meet this box's own painted border exactly, the same
    // way `viewport.rect` already meets it on the straight edges.
    ctx.scene
        .push_clip_rounded(viewport.rect, CornerRadii::all(viewport.corner_radius));
    let hits_start = ctx.hits.len();
    let primitives_start = ctx.scene.primitives.len();
    // #513 review round 9: `viewport.rect.origin.x` (border-inset), not
    // `rect.origin.x` (outer) — this is the fallback x an overlay `Custom`
    // node (no rect of its own in `layout`) gets placed at; the outer
    // box's x is exactly the bug this round's other two findings fixed for
    // ordinary descendants, just at a second, easy-to-miss call site.
    walk_children(
        tree,
        &node.children,
        ctx,
        layout,
        viewport.rect.origin.x,
        layouts,
        cache,
        stats,
    )?;
    // #513 review follow-up: this subtree's own hard rectangular clip
    // (above) lets a full-width divider hairline — `render_text_borders`'s
    // `border-b`/`border-t` chrome on a row that fills this box edge to
    // edge — paint straight through a scrolled-near corner's rounded
    // chamfer, visibly bleeding past the #505 border this function now
    // paints. Re-inset just those hairlines (not a general rounded clip —
    // #511 tracks that) before they're composited.
    reinset_hairline_dividers_to_rounded_corners(
        &mut ctx.scene.primitives[primitives_start..],
        viewport.rect,
        viewport.corner_radius,
        hairline,
    );
    ctx.scene.pop_clip();

    // #349 (review follow-up): hit-test entries get the same scissoring as
    // painted primitives, applied as a post-filter here rather than at each
    // push site — every hit the subtree pushed, whether from a built-in
    // renderer or a `Custom` one reaching `ctx.hits` directly, lands in
    // `ctx.hits[hits_start..]` by the time `walk_children` returns, so this
    // one pass catches all of them regardless of where they came from.
    // Doing it here (in the ScrollArea's own frame, which #328 already
    // forces to never be `WalkCache`-served — see `stats.saw_custom` above)
    // also means a *descendant*'s cache entry can safely still cache its
    // own hits unclipped: whatever gets replayed from that cache next frame
    // passes back through this same filter again, against whatever this
    // ScrollArea's box is *that* frame, so a stale clip baked into a cached
    // entry is never possible.
    //
    // #349 review round 3: this only ever narrows `clip_rect`, never
    // touches `rect`/`corner_radii`. An earlier version shrank `rect`
    // itself to the clip intersection and adjusted `corner_radii` to
    // match — but `rect_contains_rounded`'s own corner-radius clamp
    // (`max_r = min(rect.width, rect.height) * 0.5`) is defined relative
    // to whatever rect it's handed, so testing the *shrunk* rect was the
    // wrong shape regardless of how `corner_radii` got adjusted: a deep
    // clip left little height to clamp against, shrinking even an
    // untouched corner's real radius as a pure artifact of how much got
    // scrolled out of view, while a shallow clip (zeroing that corner's
    // radius outright) re-admitted the real chamfered sliver a
    // barely-clipped corner still mostly excludes. Keeping the entry's
    // own `rect`/`corner_radii` exactly as computed — always the
    // silhouette's true, full size — and testing `clip_rect` as a wholly
    // separate, always-hard rectangular bound (see
    // `crate::pointer::hit_entry`) sidesteps both: the real rounding is
    // always evaluated at its real size.
    //
    // #511 second review round 3: `clip_rect` alone is a plain rect, and
    // `render_scroll_area` now opens a *rounded* paint clip — a point
    // just outside this box's own rounded corner but still inside
    // `clip_rect`'s rectangular bound must still miss. `rounded_clip`
    // carries this box's own `(viewport.rect, viewport.corner_radius)`
    // alongside every ancestor's, tested as a conjunction in
    // `crate::pointer::hit_entry` (`clip_rect` stays as a cheap plain-rect
    // fast-reject ahead of it, not a replacement for it).
    //
    // Nesting composes for free: an inner `ScrollArea` may already have
    // set `clip_rect` to its own box (and `rounded_clip` to its own
    // chain); intersecting `clip_rect` (rather than the fresh
    // `viewport.rect` alone) into the new value gives the intersection of
    // every enclosing box, narrowing further on the way out and never
    // widening past an ancestor's — and appending (never replacing) onto
    // `rounded_clip`'s own chain keeps every enclosing rounded shape
    // active, the same "never drop an ancestor" fix this round's first
    // bug already made on the render side's own `ClipMask`.
    //
    // #513 review round 8: narrows against `viewport.rect`, not the outer
    // `rect` — the same paint-vs-hit drift round 4 already fixed for the
    // scrollbar thumb: a click landing in the border's own band (between
    // `rect` and `viewport.rect`) would otherwise still register against
    // whatever content's hairline-inset *paint* clip has already
    // scissored away there.
    let rounded_entry = (viewport.rect, CornerRadii::all(viewport.corner_radius));
    // Every hit in this subtree shares the *same* incoming `rounded_clip`
    // chain in the overwhelmingly common case (one `ScrollArea`, no
    // nested one splitting it) — memoize the one extra `Vec`/`Arc`
    // allocation this filter needs per distinct incoming chain, rather
    // than paying it once per hit.
    let mut rounded_cache: Option<(Option<RoundedClipChain>, RoundedClipChain)> = None;
    let clipped: Vec<HitTestEntry> = ctx
        .hits
        .drain(hits_start..)
        .filter_map(|hit| {
            let new_clip_rect = match hit.clip_rect {
                Some(ancestor_clip) => ancestor_clip.intersect(viewport.rect),
                None => viewport.rect,
            };
            // Drop entirely only once no part of the silhouette's own box
            // can possibly be visible — an early, pure-rect check (no
            // rounding) just to stop carrying forward hits that can never
            // hit-test true again; the real per-click test still happens
            // in `hit_entry` against the unmodified `rect`/`corner_radii`
            // and `rounded_clip`.
            let overlap = new_clip_rect.intersect(hit.rect);
            if overlap.size.width <= 0.0 || overlap.size.height <= 0.0 {
                return None;
            }
            let new_rounded_clip = match &rounded_cache {
                Some((cached_in, cached_out))
                    if same_rounded_clip_chain(cached_in, &hit.rounded_clip) =>
                {
                    cached_out.clone()
                }
                _ => {
                    let mut chain = hit.rounded_clip.as_deref().cloned().unwrap_or_default();
                    chain.push(rounded_entry);
                    let arc = Arc::new(chain);
                    rounded_cache = Some((hit.rounded_clip.clone(), arc.clone()));
                    arc
                }
            };
            Some(HitTestEntry {
                clip_rect: Some(new_clip_rect),
                rounded_clip: Some(new_rounded_clip),
                ..hit
            })
        })
        .collect();
    ctx.hits.extend(clipped);

    // Painted after the content (not before, like `render_card`'s
    // background chrome) so the scrollbar sits on top of whatever it
    // scrolls, matching a native scrollbar's paint order; skipped
    // entirely once there's nothing to scroll, so an ordinary
    // shorter-than-its-box `ScrollArea` paints no chrome at all.
    let scrollbar_style = ctx.theme.scrollbar();
    // A list laid over its trigger shows arrows instead.
    let aligned_list = stats.select_lists.iter().any(|(panel, list)| {
        node.parent == Some(*panel)
            && matches!(
                list.placement.side,
                mikui_core::components::select::position::ListSide::Aligned(_)
            )
    });
    if state.is_scrollable() && !aligned_list {
        // #513 review follow-up: the track/thumb are pill-shaped quads
        // flush with the container's own right edge (#194) — at either
        // scroll extreme, the thumb's own (smaller) pill rounding still
        // pokes past the #505 container's larger rounding there
        // (reproduced at the top extreme: (317.5, 1.5) sits inside the
        // thumb but outside the container's 8px corner radius; the
        // bottom extreme has the same issue). `scroll_area_regions`
        // itself now margins the track vertically on both ends (its own
        // doc comment explains why) — fed `viewport.rect`/
        // `viewport.corner_radius` (review round 8), not the outer
        // `rect`/radius, so the track/thumb are derived from the same
        // border-inset content space as the clip, and this paint and
        // `WgpuApp`'s drag/wheel hit-testing (which calls the same
        // function with the same values) can never drift apart the way
        // two separately computed rects (review round 4) did.
        scroll_area(
            ctx.scene,
            viewport.rect,
            SCROLLBAR_TRACK_WIDTH_PX,
            viewport.corner_radius,
            &state,
            &scrollbar_style,
        );
    }

    // #390: the real keyboard Tab-focus cycle (`WgpuApp::apply_tab_press`)
    // threads its current node through `ctx.focused_node`, same signal
    // `render_button` (#388) already reads — paint this box's own focus
    // ring whenever it names this `ScrollArea`. Unconditional on
    // `state.is_scrollable()`: only a non-empty `ScrollArea` is ever a Tab
    // stop in the first place (`WgpuApp::focus_order`), but "non-empty"
    // and "scrollable" aren't the same test (content can fit without
    // overflowing), so this never assumes the latter. The `!node.children
    // .is_empty()` check is kept here too, mirroring `render_button`'s own
    // belt-and-suspenders `!button.disabled` guard right beside its
    // `ctx.focused_node` check: an empty `ScrollArea` is never a Tab stop
    // in the first place, but a stale `focused_node` surviving a tree edit
    // that removed its last child must still never paint a ring around
    // nothing.
    //
    // `emit_inset_focus_ring`, not `emit_focus_ring` (#390 review round 2):
    // see this function's own doc comment for why an outset ring — the
    // convention `render_button` uses — would get scissored away entirely
    // here once a `ScrollArea` fills its parent's clip region.
    //
    // #517: `#390` predates `#480`'s `FOCUS_RING_HALO_ALPHA` halo-alpha
    // convention and was never retrofitted to it — this ring rendered at
    // `focus_ring_color`'s raw (opaque) alpha, not shadcn's
    // `focus-visible:ring-ring/50` 50%-alpha halo `render_button`'s own
    // `emit_focus_ring` call and `render_text_field`'s `emit_focus_ring`
    // call both already apply, which is why the focused list's ring read
    // as "wrong" (too solid/heavy) regardless of theme.
    //
    // #513 review round 5: the radius argument predates the #505 rounded
    // container — `emit_inset_focus_ring` already shrinks whatever
    // `corner_radius` it's handed by its own inset (clamped to 0), so a
    // bare `0.0` drew a square-cornered ring that overlapped the
    // container's own rounded corners instead of following them.
    //
    // #513 review round 8: paired with `viewport.rect`, not the outer
    // `rect` — passing the outer rect together with the *inner*
    // (border-reduced) radius would no longer be concentric with either
    // box; `viewport.rect`/`viewport.corner_radius` is the one pair that
    // is.
    if !node.children.is_empty() && ctx.focused_node == Some(node.id) {
        // The line lies inside the box, over the container's fill.
        let under = if tree
            .presentation::<mikui_runtime::view_geometry::Frameless>(node.id)
            .is_some()
            // Over a transparent window the real pixel is unknown.
            || ctx.current_background.a < 1.0
        {
            ctx.current_background
        } else {
            crate::theme::srgb_over(
                ctx.theme.scroll_area_container().fill,
                ctx.current_background,
            )
        };
        let color = crate::components::halo_color(
            scrollbar_style
                .focus_ring_color
                .multiply_alpha(FOCUS_RING_HALO_ALPHA),
            under,
            ctx.blend_space,
        );
        emit_inset_focus_ring(ctx.scene, viewport.rect, viewport.corner_radius, color);
    }

    layouts.push(NodeLayout {
        node: node.id,
        rect,
    });

    Ok(())
}

/// #513 review follow-up: re-insets any hairline divider among
/// `primitives` that lands inside `inner_rect`'s own top/bottom
/// rounded-corner band, by the same analytic rounded-rect boundary a true
/// per-pixel clip would have cut it to — see [`render_scroll_area`]'s own
/// call site doc comment for why this exists and why it's a narrow,
/// divider-shaped fix rather than #511's general rounded-clip pipeline
/// change.
///
/// Matches `render_text_borders`'s own hairline signature — no stroke,
/// square corners, thinner than two hairlines (#536 finding 2 dropped the
/// earlier "must additionally span `inner_rect`'s exact full width"
/// clause this doc comment used to describe — see this function's own
/// inline comment, below, for why: that exact-width gate always failed
/// for a `px-*`-padded container's own narrower rows, silently turning
/// this whole function into a no-op for them).
///
/// #519: called once per `ScrollArea`, over `ctx.scene.primitives
/// [primitives_start..]` — the *entire* subtree that `ScrollArea` just
/// painted, including any nested inner `ScrollArea`'s own output, not
/// just this box's immediate children. That's what makes nested
/// `ScrollArea`s compose correctly with no ancestor clip/radius stack:
/// an outer box's own call here re-examines a divider an inner box's
/// call already (potentially) trimmed, against the outer's own
/// `inner_rect`/`inner_radius`, and the `.max`/`.min` trim below only
/// ever narrows further, never re-widens past whatever the inner pass
/// already did. Don't reintroduce an exact-width (or any other) gate
/// that checks a quad's position against *this* `inner_rect` before
/// deciding whether to touch it at all — a nested inner box's own
/// divider is flush with *its own* (different) rect, never this one's,
/// so a gate like that reads `false` for every nested divider and
/// silently regresses this composition (see
/// `nested_scroll_area_divider_clearing_the_inner_top_corner_still_clears_the_outer_ones`
/// and its bottom-corner mirror, below).
fn reinset_hairline_dividers_to_rounded_corners(
    primitives: &mut [Primitive],
    inner_rect: Rect,
    inner_radius: f32,
    hairline_px: f32,
) {
    if inner_radius <= 0.0 {
        return;
    }
    // #513 review round 4: clearance is measured against the border's own
    // *inner* boundary (`inner_rect`/`inner_radius` — the content clip
    // rect's rounded silhouette, if it had one; it's a hard rectangle in
    // practice, but this is the shape a true rounded clip would cut to),
    // not the outer `rect`/radius the border itself is painted at. The
    // outer radius is where the border starts, not where it's safe for
    // content to end — a divider that only clears the *outer* radius can
    // still land inside the border's own annular band, between the inner
    // and outer radius (reproduced: at the fixture's existing 35px-offset
    // repro, point (3.5, 2.5) lies inside that annulus, overpainting the
    // border, even though it clears the outer radius's own corner cut).
    //
    // #513 review round 8: `inner_rect`/`inner_radius` are computed
    // exactly once, by [`crate::components::ScrollAreaViewport`] — this
    // function used to re-derive them itself from the outer `rect`,
    // corner radius, and hairline width, duplicating the exact formula
    // `render_scroll_area`'s content clip (and now its scroll-limit and
    // scrollbar geometry too) also needs, with every re-derivation a
    // fresh chance to drift from the others.
    let max_radius = inner_radius
        .min(inner_rect.size.width * 0.5)
        .min(inner_rect.size.height * 0.5);

    // #267 review follow-up: a divider nested inside an active
    // `Primitive::PushTransform`/`PopTransform` scope (e.g. a row scaled
    // down via `set_scale`) must be tested against its real, transformed
    // footprint — not its pre-transform layout `rect` — or a divider
    // whose transformed position has moved well clear of the corners
    // still gets trimmed as if it never moved (reproduced: a `ScrollArea`
    // row's `border-t` divider, flush with the untransformed top edge,
    // scaled to `0.5` around its own row's center moves well clear of the
    // top corner band, but the old code trimmed it anyway since it only
    // ever read `quad.rect` directly). `inner_rect`/`inner_radius` and
    // every *untransformed* quad already share one flat, pre-transform
    // layout space — this stack starts fresh at identity and only
    // accumulates the transform scopes opened *within* this slice
    // (`walk_children`'s own descendants, from `render_scroll_area`'s own
    // call site), so it stays in that same shared space rather than
    // composing in whatever ambient transform this `ScrollArea` itself
    // might also be under (that ambient scope, if any, brackets this
    // entire call from the *outside* and never appears in this slice).
    let mut transform_stack = vec![ActiveTransform::IDENTITY];
    for primitive in primitives.iter_mut() {
        match primitive {
            Primitive::PushTransform(local) => {
                let active = transform_stack
                    .last()
                    .copied()
                    .unwrap_or(ActiveTransform::IDENTITY);
                transform_stack.push(active.compose_local(*local));
                continue;
            }
            Primitive::PopTransform => {
                transform_stack.pop();
                continue;
            }
            _ => {}
        }
        let Primitive::Quad(quad) = primitive else {
            continue;
        };
        // #536 finding 2: this used to require the quad to *span
        // `inner_rect`'s full width* before trimming it at all — correct
        // only when the `ScrollArea` itself has no horizontal padding, so
        // a row's `border-b` divider is flush with `inner_rect`'s own
        // edges (round 9's fix, above). A `px-*` container lays its rows
        // out narrower than `inner_rect` (inset by that padding on top of
        // the border), so a divider flush with the *padded* content's
        // edges fails the exact-width match and the whole function
        // silently no-ops for it — even though, at a scrolled-near
        // corner, it still reaches well inside the unsafe band.
        //
        // Trimming by intersecting the quad's own existing horizontal
        // span with the safe interior bounds (below) subsumes the old
        // full-width case instead of special-casing it: a full-width
        // divider's span already equals `inner_rect`'s, so intersecting
        // shrinks it exactly as before; a padded, already-narrower
        // divider only loses whatever sliver of *its own* span still
        // overlaps the unsafe band, never widening back out to
        // `inner_rect`'s edges the way re-deriving the rect from
        // `inner_rect` outright (the old `quad.rect.origin.x =
        // inner_rect.origin.x + inset` below) would have.
        if quad.stroke.is_some()
            || quad.corner_radii != CornerRadii::all(0.0)
            || quad.rect.size.height > hairline_px * 1.5
        {
            continue;
        }

        let active = transform_stack
            .last()
            .copied()
            .unwrap_or(ActiveTransform::IDENTITY);
        // A rotation mixes the x/y axes, so a divider's own local y no
        // longer lines up with "vertical distance from a straight edge"
        // at all once rotated — the whole corner-inset premise (a
        // horizontal band hugging a straight top/bottom edge) stops
        // applying, and the AABB-based approximation below would corrupt
        // an untransformed-safe divider instead of merely under- or
        // over-trimming one (advisor review: a divider whose local rect
        // sits nowhere near either edge can still produce a y-spanning
        // AABB under a 90° rotation, mapping its *far* corners back to a
        // near-zero local width — collapsing a divider the pre-#267 code
        // never touched at all). Composing any number of *pure-scale*
        // `PushTransform` scopes keeps `b`/`c` at exactly `0.0` (`sin(0)
        // == 0` exactly, and `Affine2::compose` only ever sums products
        // that include one of them), so this check is exact, not a
        // tolerance guess — leave a rotated divider untouched rather
        // than approximate it (disclosed in "Not built in this PR").
        if active.affine.b != 0.0 || active.affine.c != 0.0 {
            continue;
        }
        // Exact float equality against the untouched `IDENTITY` constant
        // is safe here: the stack only ever holds anything else once a
        // real `PushTransform` composed onto it, so the vast majority of
        // dividers (no active transform at all) take this branch with no
        // arithmetic — and so no floating-point drift — on top of the
        // pre-#267 behavior below.
        let transformed_rect = if active.affine == Affine2::IDENTITY {
            quad.rect
        } else {
            active.affine.transform_rect_bounds(quad.rect)
        };

        // The divider's own edge closer to the nearer straight edge sets
        // the conservative (largest) inset its full thin height needs —
        // `rounded_corner_inset` only shrinks as the distance from the
        // straight edge grows, so the closer edge always needs at least
        // as much inset as the farther one. Measured against the
        // *transformed* footprint (identical to `quad.rect` when
        // `active` is identity) — a scaled-down divider's real on-screen
        // position can clear the corner band even though its
        // pre-transform `rect` alone never moved.
        let dist_from_top = transformed_rect.origin.y - inner_rect.origin.y;
        let dist_from_bottom = inner_rect.height_end() - transformed_rect.height_end();
        let inset = if dist_from_top < max_radius {
            rounded_corner_inset(dist_from_top.max(0.0), max_radius)
        } else if dist_from_bottom < max_radius {
            rounded_corner_inset(dist_from_bottom.max(0.0), max_radius)
        } else {
            continue;
        };
        if inset <= 0.0 {
            continue;
        }
        let safe_left = inner_rect.origin.x + inset;
        let safe_right = inner_rect.width_end() - inset;
        let new_left = transformed_rect.origin.x.max(safe_left);
        let new_right = transformed_rect.width_end().min(safe_right);

        if active.affine == Affine2::IDENTITY {
            quad.rect.origin.x = new_left;
            quad.rect.size.width = (new_right - new_left).max(0.0);
            continue;
        }

        if new_right <= new_left {
            // Trimmed away entirely — the exact local position no longer
            // matters once nothing of it is left to paint.
            quad.rect.size.width = 0.0;
            continue;
        }
        if new_left == transformed_rect.origin.x && new_right == transformed_rect.width_end() {
            // The transformed footprint already sat entirely inside the
            // safe interior — nothing to trim. `continue` rather than
            // fall through into the inverse mapping below, which would
            // otherwise round-trip `quad.rect` through a divide for no
            // reason and risk introducing float noise into an otherwise
            // byte-for-byte-unchanged quad.
            continue;
        }
        // Map the trimmed edges back out of transformed space into the
        // quad's own local (pre-transform) space — whatever reads
        // `quad.rect` later (vertex generation) re-applies `active` on
        // top of it again, so the trim has to be undone here first or it
        // would land at the wrong place, and by the wrong amount under a
        // non-`1.0` scale, once actually rendered. Gated to a
        // rotation-free (pure-scale) affine above, so undoing it is just
        // dividing back out the uniform scale factor (`a`, equal to `d`
        // for any such affine) and subtracting the translation — no need
        // for a full affine inverse.
        if active.affine.a == 0.0 {
            // A collapsed (zero-area) transform already renders this quad
            // at zero size regardless of its own `rect` — leave it as-is
            // rather than divide by zero.
            continue;
        }
        let local_left = (new_left - active.affine.tx) / active.affine.a;
        let local_right = (new_right - active.affine.tx) / active.affine.a;
        let (local_left, local_right) = (local_left.min(local_right), local_left.max(local_right));
        quad.rect.origin.x = local_left;
        quad.rect.size.width = (local_right - local_left).max(0.0);
    }
}

/// The horizontal distance a rounded rect's own quarter-circle boundary
/// cuts in from a straight edge, at vertical distance `edge_dist` from
/// that same edge (clamped to `[0, corner_radius]`) — the standard
/// circle-corner formula: a quarter circle of `corner_radius` centered
/// `corner_radius` in from both the straight edge and the corner, so at
/// height `y` above the edge its boundary sits `r - sqrt(r^2 - (r - y)^2)`
/// in from that edge (`0` at `y == corner_radius`, `corner_radius` itself
/// at `y == 0`, the corner's very tip).
fn rounded_corner_inset(edge_dist: f32, corner_radius: f32) -> f32 {
    let r = corner_radius;
    let y = edge_dist.clamp(0.0, r);
    r - (r * r - (r - y) * (r - y)).max(0.0).sqrt()
}

/// A `Text` node's own `text-*` class (e.g. `text-foreground`) wins; absent
/// one, it inherits the nearest ancestor `View`/`Card`'s foreground role
/// (set in `render_view`/`render_card`), falling back to whatever the
/// ambient cascade itself seeded (`inherited`). Promoted out of
/// `render_text` (#589) so `crate::conformance`'s ancestor-aware snapshot
/// builder resolves a `Text` node's color through the exact same function —
/// one source of truth, not a second copy that could drift from it.
pub(crate) fn resolve_text_color(
    style: &ResolvedStyle,
    theme: &WgpuTheme,
    inherited: Color,
) -> Color {
    match style.foreground {
        Some(role) => color_role_foreground(role, theme),
        None => inherited,
    }
}

/// The lines a painted `Text` primitive shows, as `(text, left, right)` in
/// scene coordinates, spaces at either end left out. `faces` are the regular,
/// bold and medium fonts the frame was walked with. For browser checks.
#[doc(hidden)]
pub fn debug_text_lines(
    text: &Text,
    system: &dyn TextSystem,
    [regular, bold, medium]: [Option<FontId>; 3],
) -> Vec<(String, f32, f32)> {
    let faces = TextFaces {
        regular,
        bold,
        medium,
    };
    let line_height = text.style.line_height_px.max(1.0);
    let spec = LayoutSpec {
        font_id: faces
            .for_weight(text.style.weight)
            .unwrap_or(FontId::BITMAP),
        font_size_px: text.style.font_size_px,
        line_height_px: line_height,
        align: map_align(text.style.align),
        max_lines: Some(line_budget(text.rect.size.height, line_height)),
        ..LayoutSpec::default()
    };
    let chars: Vec<char> = text.content.chars().collect();
    // By baseline: the first and last character and the inked extent.
    let mut lines: Vec<(f32, usize, usize, f32, f32)> = Vec::new();
    let (runs, clusters) =
        system.layout_with_clusters(&text.content, &spec, Some(text.rect.size.width));
    // The last character of the cluster that starts at each character.
    let ends: std::collections::HashMap<usize, usize> = clusters
        .iter()
        .flat_map(|clusters| clusters.iter())
        .map(|cluster| {
            let first = text.content[..cluster.bytes.start].chars().count();
            let count = text.content[cluster.bytes.clone()].chars().count();
            (first, first + count.saturating_sub(1))
        })
        .collect();
    for run in runs {
        for glyph in &run.glyphs {
            let cluster = glyph.cluster as usize;
            if chars.get(cluster).is_none_or(|ch| ch.is_whitespace()) {
                continue;
            }
            let left = text.rect.origin.x + run.origin_x_px + glyph.x_px;
            let right = left + glyph.x_advance_px;
            let baseline = run.line_y_baseline_px;
            let last = ends.get(&cluster).copied().unwrap_or(cluster);
            match lines
                .iter_mut()
                .find(|line| (line.0 - baseline).abs() < 0.5)
            {
                Some(line) => {
                    line.1 = line.1.min(cluster);
                    line.2 = line.2.max(last);
                    line.3 = line.3.min(left);
                    line.4 = line.4.max(right);
                }
                None => lines.push((baseline, cluster, last, left, right)),
            }
        }
    }
    lines.sort_by(|a, b| a.0.total_cmp(&b.0));
    lines
        .into_iter()
        .map(|(_, first, last, left, right)| (chars[first..=last].iter().collect(), left, right))
        .collect()
}

/// A text leaf's alignment: a modal header's when its layout set one, else the
/// leaf's classes and direction.
fn text_leaf_align(layout: &mikui_layout::LayoutResult, node: &mikui_runtime::Node) -> TextAlign {
    use mikui_style::modal::HeaderAlign;
    let center = match layout.text_align(node.id) {
        Some(align) => align == HeaderAlign::Center,
        None => node.resolved.text_center,
    };
    if center {
        TextAlign::Center
    } else if layout.is_rtl(node.id) {
        TextAlign::End
    } else {
        TextAlign::Start
    }
}

/// The box a leaf's lines are wrapped and aligned in, as an offset into its
/// `width` and a width: a balanced text's narrower box, placed so that its
/// lines are aligned in the full width.
fn wrap_box(
    layout: &mikui_layout::LayoutResult,
    id: NodeId,
    align: TextAlign,
    width: f32,
) -> (f32, f32) {
    let Some(wrap) = layout.text_wrap_width_px(id).filter(|&wrap| wrap < width) else {
        return (0.0, width);
    };
    let offset = match align {
        TextAlign::Start => 0.0,
        TextAlign::Center => (width - wrap) * 0.5,
        TextAlign::End => width - wrap,
    };
    (offset, wrap)
}

fn render_text(
    node: &mikui_runtime::Node,
    text: &mikui_runtime::TextProps,
    ctx: &mut WgpuRenderCtx<'_>,
    rect: Rect,
    layout: &WalkLayout<'_>,
    layouts: &mut Vec<NodeLayout>,
) {
    if let Some(text) = ctx
        .tree
        .presentation::<mikui_style::element::PreformattedText>(node.id)
    {
        let offset = layout
            .text_offsets
            .and_then(|offsets| offsets.get(&node.id))
            .copied()
            .unwrap_or_default();
        preformatted::paint(ctx, rect, text, offset);
        layouts.push(NodeLayout {
            node: node.id,
            rect,
        });
        return;
    }
    let style = &node.resolved;
    let font_size = text_font_size_px(text.variant, style);
    let paragraph = ctx.tree.presentation::<Paragraph>(node.id);
    let line_height = resolved_line_height_px(font_size, style, paragraph);

    let group = mikui_core::components::input_group::slot_parent(ctx.tree, node);
    let body_style = ctx.theme.body_style();
    let color = resolve_text_color(style, ctx.theme, ctx.current_foreground);

    let color = if group.is_some_and(|(group, _)| {
        group
            .class
            .raw()
            .split_whitespace()
            .any(|c| c == "input-group-disabled")
    }) {
        color.multiply_alpha(DISABLED_ALPHA_FACTOR)
    } else {
        color
    };
    let color = conversation::text(ctx, node, rect, color);
    let slot = node.class.conversation();
    if slot.is_some() {
        ctx.scene.push_clip(rect);
    }

    let align = text_leaf_align(layout.geometry, node);

    let text_style = TextStyle {
        font_size_px: font_size,
        line_height_px: line_height,
        color,
        align,
        weight: resolved_font_weight(style),
        ..body_style
    };

    // #432: a bare `Text` leaf's own `border`/`border-t`/`border-b` paints
    // a hairline on `rect` (its own border-box, already widened by any
    // `px-*`/`py-*` padding — see `mikui_layout::leaf_padding_px` below)
    // before the glyphs themselves, same chrome-then-content order
    // `render_view`'s own `bg-card`/`border` quad uses.
    render_text_borders(ctx, style, rect);

    // #432: `px-*`/`py-*` insets the glyphs by exactly the padding
    // `mikui_layout::compute_layout` already baked into `rect`'s size for
    // this leaf, so the two can never disagree — the same "one source of
    // truth, read twice" contract #179's comment below relies on for
    // height/line-count agreement.
    //
    // #439 review rounds 2 and 3 each tried recovering this leaf's content
    // width at render time — first by subtracting padding back out of
    // `rect` plus its own independent epsilon (round 2, which compounded
    // with `mikui_layout::flex`'s own slack and could show content that
    // didn't actually fit at layout time), then by replaying `flex`'s
    // formula against `rect`'s width after making that width `avail_width`
    // verbatim (round 3, which fixed the first bug but broke shrink-to-fit
    // sizing for every `Text` leaf, since that same `rect` width also feeds
    // every ancestor's own sizing/alignment decisions — see
    // `mikui_layout::flex`'s `Text` arm doc comment).
    //
    // The actual fix: don't reconstruct this at all. `measured_content_width`
    // is the exact value `mikui_layout::flex`'s `Text` arm measured
    // against, threaded straight through `LayoutResult::text_content_width_px`
    // — no arithmetic on either end, so it can't disagree with what layout
    // decided. The `rect.size.width`-based fallback below only matters for
    // a legacy renderer recursing without declaring container layout.
    let (pad_x, pad_y) = mikui_layout::leaf_padding_px(style);
    let inner_width = layout
        .geometry
        .text_content_width_px(node.id)
        .unwrap_or_else(|| {
            (rect.size.width - pad_x * 2.0 + mikui_layout::WIDTH_RECOVERY_EPSILON_PX).max(0.0)
        });
    // #505 review follow-up: `rect`'s own height was grown by
    // `text_border_insets_px` (mirrored here, same theme-sourced hairline
    // width) to make room for the border this leaf paints below — the
    // content/glyph area must stay inset past *that* too, on top of the
    // padding, or the glyphs would stretch into the space the border
    // reserved rather than the border sitting outside the padding box the
    // way CSS's own auto-height border-box model does.
    let (border_top, border_bottom) =
        text_border_insets_px(style, ctx.theme.tokens.spacing.stroke_width_hairline);
    let pad_y = if matches!(
        slot,
        Some(
            mikui_runtime::conversation::ConversationSlot::AttachmentMedia { .. }
                | mikui_runtime::conversation::ConversationSlot::MessageAvatar
        )
    ) {
        ((rect.size.height - line_height) / 2.0).max(0.0)
    } else {
        pad_y
    };
    let (offset, inner_width) = wrap_box(layout.geometry, node.id, align, inner_width);
    let content_rect = Rect::new(
        Point::new(
            rect.origin.x + pad_x + offset,
            rect.origin.y + pad_y + border_top,
        ),
        Size::new(
            inner_width,
            (rect.size.height - pad_y * 2.0 - border_top - border_bottom).max(0.0),
        ),
    );

    // #179: `rect`'s height already reserves exactly as many lines as the
    // real text system produces at this width — not a character-count
    // estimate — because `WgpuLeafMeasure::measure_text` (run during the
    // upfront `mikui_layout::compute_layout` pass, not here) builds the
    // identical `LayoutSpec` `tessellation::tessellate_text` builds for
    // this same `Text` primitive and reserves `line_height * runs.len()`.
    // `tessellate_text` derives its own `max_lines` from that height later
    // — same text system, same spec, same width, so the two can never
    // disagree.
    let underline = crate::components::underline::hovered(ctx.tree, ctx.hovered_node, node.id)
        .or_else(|| {
            ctx.tree
                .presentation::<mikui_style::element::Underline>(node.id)
                .copied()
        });
    // A hover underline takes the shaped path at rest too, so the glyphs do
    // not move when the pointer arrives.
    let decorated = underline.is_some()
        || ctx
            .tree
            .presentation::<mikui_style::element::HoverUnderline>(node.id)
            .is_some();
    let shimmer = ctx
        .tree
        .presentation::<mikui_style::element::Shimmer>(node.id)
        .is_some();
    let prepared = layout.labels.and_then(|labels| labels.get(&node.id));
    let selectable = layout
        .selection
        .filter(|_| mikui_core::text_selection::takes_part(ctx.tree, node.id));
    let painting = selectable.map(|frame| {
        #[cfg_attr(not(feature = "opentype-shaping"), allow(unused_mut))]
        let mut content = content_rect;
        #[cfg(feature = "opentype-shaping")]
        let prepared = prepared.map(|label| {
            if layout.geometry.is_rtl(node.id) {
                content.origin.x +=
                    label_start_offset(inner_width, label.measured.logical_width_px);
            }
            Arc::new(selection::PreparedRuns {
                measured: label.measured.runs.clone(),
                paint: label.paint_runs.to_vec(),
                clusters: crate::text_selection::bidi_clusters(label.layout),
            })
        });
        #[cfg(not(feature = "opentype-shaping"))]
        let prepared = None;
        let shape = selection::TextBox {
            rect: content,
            font_size,
            line_height,
            align,
            weight: text_style.weight,
            faces: layout.text_measure.text_faces(),
            plain: !(decorated || shimmer),
            prepared,
        };
        (
            frame,
            selection::highlight(frame, ctx, node.id, rect, shape, color),
        )
    });
    // After the highlight, which no decoration repaints.
    let first_glyph = ctx.scene.primitives.len();
    if let Some((_, painting)) = &painting {
        painting.glyphs(ctx);
    } else if let Some(label) = prepared {
        let mut origin = content_rect.origin;
        if layout.geometry.is_rtl(node.id) {
            origin.x += label_start_offset(inner_width, label.measured.logical_width_px);
        }
        ctx.scene.primitives.extend(
            label
                .paint_runs
                .iter()
                .map(|run| Primitive::PositionedText {
                    run: Arc::new(run.clone()),
                    origin,
                    color,
                }),
        );
    } else if let Some(rich) = ctx.tree.rich_text(node.id) {
        let rich_layout = layout
            .text_measure
            .prepare_rich_text(rich, text.variant, style, paragraph)
            .layout(Some(inner_width), align);
        ctx.scene
            .primitives
            .extend(
                rich_layout
                    .runs
                    .into_iter()
                    .map(|run| Primitive::PositionedText {
                        run: std::sync::Arc::new(run),
                        origin: content_rect.origin,
                        color,
                    }),
            );
    } else if decorated || shimmer {
        // Shape once so decorations follow the actual baseline and advance
        // of each wrapped run. Reuse those glyphs across highlight clips.
        let spec = LayoutSpec {
            font_id: layout
                .text_measure
                .text_faces()
                .for_weight(text_style.weight)
                .unwrap_or(FontId::BITMAP),
            font_size_px: font_size,
            line_height_px: line_height,
            align: map_align(align),
            max_lines: Some(line_budget(content_rect.size.height, line_height)),
            ..LayoutSpec::default()
        };
        let mut runs = ctx
            .text_system
            .layout(&text.content, &spec, Some(inner_width));
        // Positioned runs no longer carry their source string. Retain the
        // scalar used by the normal bitmap fallback if outline extraction
        // fails, without replacing layout-synthesized glyphs like ellipses.
        let chars: Vec<_> = text.content.chars().collect();
        for run in &mut runs {
            if run.render_class == mikui_text::TextRenderClass::Slug {
                for glyph in &mut run.glyphs {
                    if glyph.fallback_char.is_none() {
                        glyph.fallback_char = chars.get(glyph.cluster as usize).copied();
                    }
                }
            }
        }
        ctx.scene
            .primitives
            .extend(runs.into_iter().map(|run| Primitive::PositionedText {
                run: Arc::new(run),
                origin: content_rect.origin,
                color,
            }));
    } else {
        ctx.scene.text(Text {
            rect: content_rect,
            content: text.content.clone(),
            style: text_style,
        });
    }

    if let Some(line) = underline {
        let shaped: Vec<_> = ctx.scene.primitives[first_glyph..]
            .iter()
            .filter_map(|primitive| match primitive {
                Primitive::PositionedText { run, origin, .. } => Some((run.clone(), *origin)),
                _ => None,
            })
            .collect();
        // Rich runs index their own spans, not `text.content`.
        let content = match ctx.tree.rich_text(node.id) {
            Some(_) => "",
            None => text.content.as_str(),
        };
        let lines = ctx.scene.primitives.len();
        let shaped = shaped.iter().map(|(run, origin)| (run.as_ref(), *origin));
        #[cfg(feature = "slug")]
        let painted = {
            let faces = ctx.registry.text_faces.get();
            crate::components::underline::painted(
                ctx.scene,
                shaped.clone(),
                &[faces.regular, faces.bold, faces.medium],
                ctx.text_system,
                ctx.registry.device_pixel_ratio,
            )
        };
        crate::components::underline::runs(
            ctx.scene,
            shaped,
            content,
            color,
            line,
            #[cfg(feature = "slug")]
            &painted,
        );
        if let Some((_, painting)) = &painting {
            painting.underlines(ctx, lines);
        }
    }
    if shimmer {
        if let Some(seconds) = ctx.registry.animation_seconds {
            shimmer::paint(
                ctx,
                first_glyph,
                content_rect,
                font_size,
                seconds,
                layout.geometry.is_rtl(node.id),
            );
        }
    }
    if let Some((frame, painting)) = painting {
        painting.finish(frame, ctx);
    }
    if slot.is_some() {
        ctx.scene.pop_clip();
    }
    layouts.push(NodeLayout {
        node: node.id,
        rect,
    });
}

/// Paints `style`'s `border`/`border-t`/`border-b` hairlines on `rect`
/// (#432) — the `Text`-leaf counterpart to [`render_view`]'s `style.border`
/// quad, since before this no `NodeKind` painted a *directional* border at
/// all (`border_top`/`border_bottom` parsed into `ResolvedStyle` but never
/// consumed — see `mikui_runtime::style`). `border` (all sides) wins
/// outright over the two directional flags and returns early: the class
/// parser gives `border-b border` on one node no special combination rule,
/// so drawing the full outline once already covers the bottom edge the
/// directional flag would otherwise paint again.
fn render_text_borders(ctx: &mut WgpuRenderCtx<'_>, style: &ResolvedStyle, rect: Rect) {
    // #1240: the translucent `--border`, solved for this target.
    let color = crate::theme::stroke_for_blend_space(
        ctx.theme.tokens.border,
        Color::TRANSPARENT,
        ctx.current_background,
        ctx.blend_space,
    );
    let width = ctx.theme.tokens.spacing.stroke_width_hairline;
    if style.border {
        ctx.scene.primitives.push(Primitive::Quad(Quad {
            rect,
            fill: Color::TRANSPARENT,
            corner_radii: CornerRadii::all(0.0),
            stroke: Some(Stroke { color, width }),
        }));
        return;
    }
    if style.border_top {
        ctx.scene.primitives.push(Primitive::Quad(Quad {
            rect: Rect::new(rect.origin, Size::new(rect.size.width, width)),
            fill: color,
            corner_radii: CornerRadii::all(0.0),
            stroke: None,
        }));
    }
    if style.border_bottom {
        let y = rect.origin.y + rect.size.height - width;
        ctx.scene.primitives.push(Primitive::Quad(Quad {
            rect: Rect::new(
                Point::new(rect.origin.x, y),
                Size::new(rect.size.width, width),
            ),
            fill: color,
            corner_radii: CornerRadii::all(0.0),
            stroke: None,
        }));
    }
}

/// What a particular [`mikui_runtime::NodeKind::Button`] sees of the state
/// [`resolve_button_colors`] needs: the node's own class-resolved
/// `ResolvedStyle`, `disabled`, and whether the real pointer currently
/// hovers/arms it (#589) — bundled into one struct rather than five loose
/// arguments (`clippy::too_many_arguments`), and so a second caller
/// (`crate::conformance`'s snapshot builder) can build one without reaching
/// into a live [`WgpuRenderCtx`] it doesn't have.
pub(crate) struct ButtonColorInput<'a> {
    pub resolved: &'a ResolvedStyle,
    pub disabled: bool,
    pub hovered: bool,
    pub armed: bool,
    /// #582: `true` while a `Command`'s own `highlighted` index names
    /// this exact `Button` (`ctx.highlighted_node == Some(node.id)`) —
    /// keyboard-driven, not a pointer state like `hovered`/`armed`, but
    /// painted with the same fallback look (no class-declared override
    /// channel of its own) since there's no real need for a fourth
    /// distinct visual: see [`resolve_button_colors`]'s own doc for
    /// where it slots into the precedence order.
    pub highlighted: bool,
    pub backdrop: Color,
    pub blend_space: BlendSpace,
}

#[cfg(all(test, feature = "gpu-tests"))]
#[path = "translucent_theme_gpu.rs"]
mod translucent_theme_gpu;

/// The outline a browser draws round a focused plain link (`outline-style:
/// auto`): 2 px, flush with the box, slightly rounded.
fn emit_link_outline(scene: &mut Scene, rect: Rect, color: Color) {
    crate::components::emit_ring(scene, rect, CornerRadii::all(1.0), 2.0, color);
}

/// The halo of a sized button, at its CSS alpha. `focus_ring_color` of the
/// resolved style is its focus border, which is not the ring colour for every
/// variant.
pub(crate) fn sized_focus_ring(theme: &WgpuTheme, variant: &str, inline: bool) -> Color {
    let ring = |dark| {
        let paint = mikui_style::button::colors(variant, dark, inline);
        crate::theme::recipe_color(paint.focus_ring, &theme.tokens)
    };
    ring(false).lerp(ring(true), theme.tokens.input_idle_fill_opacity)
}

/// Resolves a [`mikui_runtime::NodeKind::Button`]'s fill/stroke/label for
/// the current frame (#589, promoted from `render_button`'s own inline
/// logic so `crate::conformance`'s ancestor-aware snapshot builder can
/// compute the exact same colors `render_button` paints — one source of
/// truth, not a second copy that could drift from it per the #577 "known
/// gaps" discipline). `input.disabled`, `input.armed` (#366), and
/// `input.hovered` (#294) each may pick a `ResolvedStyle`-carried color
/// override for this node's fill or label. Disabled takes precedence.
/// For enabled buttons, a class-declared `active:` (while armed) wins over
/// `hover:` (while hovered) independently for background and foreground (#359).
/// Each channel falls back to the variant's state colors. Hovered Destructive
/// and Ghost buttons keep their CSS hover colors through a press (#487).
/// See
/// [`mikui_runtime::style`]'s module docs
/// ("Backend wiring of state variants") for how a real render's
/// `hovered`/`armed` get here in the first place (`WgpuApp`'s real pointer
/// hover/press tracking, threaded through
/// [`WalkOptions::hovered_node`]/[`WalkOptions::armed_node`]). Returns the
/// `(variant, size)`-resolved [`ButtonStyle`] alongside the three resolved
/// colors so a caller never has to call [`WgpuTheme::button_style`] a
/// second time (and risk passing a different `(variant, size)` than the one
/// these colors were actually resolved against).
///
/// Returns, after the style and the three real painted colors, three more:
/// `base_fill`/`base_stroke`/`base_label` (#533) — this same button's
/// *enabled*-look fill/stroke/label, with no disabled dimming and (unlike
/// `fill`/`stroke_color`/`label_color` in the disabled branch) no
/// backdrop-compositing baked in either. The native disabled-layer path
/// uses these in place of
/// `fill`/`stroke_color`/`label_color`, to paint a disabled button's own
/// `Primitive::PushLayer`/`PopLayer` span: the real render pipeline's own
/// cross-draw GPU blend composites that paint over the transparent scratch
/// layer (no backdrop involved yet), and the layer compositor's own
/// shader composites the finished layer over the real backdrop afterward
/// — baking a backdrop composite in here too would double it. Equal to
/// `fill`/`stroke_color`/`label_color` in every other branch, where no
/// layer is ever pushed and the distinction is moot.
pub(crate) fn resolve_button_colors(
    theme: &WgpuTheme,
    variant: ThemeButtonVariant,
    size: ButtonSize,
    input: ButtonColorInput<'_>,
) -> (ButtonStyle, Color, Color, Color, Color, Color, Color) {
    button_colors(theme, variant, size, input, false, false)
}

pub(crate) fn button_colors(
    theme: &WgpuTheme,
    variant: ThemeButtonVariant,
    size: ButtonSize,
    input: ButtonColorInput<'_>,
    grouped: bool,
    sized: bool,
) -> (ButtonStyle, Color, Color, Color, Color, Color, Color) {
    // #492 review: resolve for the real `blend_space`/`backdrop` this
    // frame actually composites against, not a hardcoded
    // `BlendSpace::Linear`/`tokens.card_fill` guess — `ButtonVariant::
    // Outline`'s translucent idle/hover fills need the right correction
    // for the real target (see `WgpuTheme::button_style_for_blend_space`'s
    // own doc comment), the same reason this function already threads
    // `input.blend_space`/`input.backdrop` through `disabled_dim`/
    // `composite_over` below rather than assuming one.
    let mut style =
        theme.button_style_for_blend_space(variant, size, input.blend_space, input.backdrop);
    if sized {
        let variant = match variant {
            ThemeButtonVariant::Default => "primary",
            ThemeButtonVariant::Secondary => "secondary",
            ThemeButtonVariant::Destructive => "destructive",
            ThemeButtonVariant::Outline => "outline",
            ThemeButtonVariant::Ghost => "ghost",
            ThemeButtonVariant::Link => "link",
        };
        let tokens = &theme.tokens;
        let mix = tokens.input_idle_fill_opacity;
        let light = mikui_style::button::colors(variant, false, false);
        let dark = mikui_style::button::colors(variant, true, false);
        let resolve = |light, dark| {
            crate::theme::recipe_color(light, tokens)
                .lerp(crate::theme::recipe_color(dark, tokens), mix)
        };
        let fill = |light, dark| {
            let paint = resolve(light, dark);
            if variant == "destructive" {
                composite_over(paint, input.backdrop, BlendSpace::SrgbDirect)
            } else {
                crate::theme::css_neutral_fill(paint, input.backdrop, input.blend_space)
            }
        };
        let border = |light, dark| {
            crate::theme::css_neutral_fill(resolve(light, dark), input.backdrop, input.blend_space)
        };
        // Keep application-level overrides for the primary idle appearance.
        if variant != "primary" {
            style.idle_fill = fill(light.idle.fill, dark.idle.fill);
            style.idle_label = resolve(light.idle.text, dark.idle.text);
        }
        style.active_fill = fill(light.hover.fill, dark.hover.fill);
        if variant != "primary" {
            style.active_label = resolve(light.hover.text, dark.hover.text);
        }
        style.idle_stroke = border(light.idle.border, dark.idle.border);
        style.active_stroke = border(light.hover.border, dark.hover.border);
        style.focus_ring_color = if variant == "outline" {
            // In dark this is the idle border, so it is resolved like one.
            border(light.focus_border, dark.focus_border)
        } else if variant == "destructive" && input.backdrop.a >= 1.0 {
            // The reference clips the fill to the padding box, so this
            // translucent border lies over the page, not over the fill.
            crate::theme::srgb_over(
                resolve(light.focus_border, dark.focus_border),
                input.backdrop,
            )
        } else {
            resolve(light.focus_border, dark.focus_border)
        };
    }
    if grouped {
        style.corner_radius = (theme.tokens.spacing.radius_relaxed - 5.0).max(0.0);
        style.label_style.font_size_px = 14.0;
        style.label_style.line_height_px = 20.0;
        if variant == ThemeButtonVariant::Ghost {
            style.idle_fill = Color::TRANSPARENT;
            style.idle_label = theme.tokens.muted_foreground;
            style.active_fill = theme
                .tokens
                .accent
                .multiply_alpha(1.0 - 0.5 * theme.tokens.input_idle_fill_opacity);
            style.active_label = theme.tokens.accent_foreground;
        }
    }

    // #245: a disabled button dims fill/stroke/label by the exact same
    // sRGB-correct `disabled_dim` helper `components::button::button_with`
    // applies (#506), and — below — retains an inert silhouette to block
    // controls painted underneath. Only enabled buttons get the expanded
    // touch-target strips.
    //
    // #294: a `disabled:*` class override (`ResolvedStyle::disabled_colors`)
    // picks the fill/label *role* in place of the button's own idle
    // fill/label — `mikui-console`'s `button_styled_content` mirrors this —
    // but `disabled_dim` still dims whatever color results, so a
    // disabled button stays visually distinct from its enabled look even
    // when the class string authors a disabled-specific color (#245's
    // invariant). `StateStyle` carries no border role, so `stroke_color`
    // is always the dimmed idle stroke, override or not — same as hover's
    // treatment below leaves the border alone.
    if input.disabled {
        let (bg_override, fg_override) = input.resolved.disabled_colors().unwrap_or((None, None));
        // #506 review round 5: `disabled_dim` reproduces CSS group
        // opacity (see its own doc comment), override or not, with no
        // per-variant precomputation. `input.backdrop` — not
        // `style.disabled_backdrop`'s theme-level guess — is the button's
        // real ambient backdrop: the nearest ancestor `Card`/`bg-*` fill,
        // or the page itself with neither. The border/label paint on top
        // of the *fill*, not directly on that backdrop, so they resolve
        // against the fill's own real composited appearance first.
        let backdrop = input.backdrop;
        let fill_color = bg_override.map_or(style.idle_fill, |role| color_role_fill(role, theme));
        let label = fg_override.map_or(style.idle_label, |role| color_role_foreground(role, theme));
        let visible_fill = composite_over(fill_color, backdrop, input.blend_space);
        return (
            style,
            disabled_dim(fill_color, backdrop, backdrop, input.blend_space),
            // #533: the border's own composite over the fill goes through
            // `disabled_stroke_color`, not a bare `disabled_dim` call — see
            // that function's own doc. `render_button` (this file) always
            // paints one combined `Quad` with both `fill` and `stroke` set,
            // in every build — `StrokeDrawShape::Combined` always, never
            // picked by the crate's `slug` feature (#533 review P2: that
            // used to be wrong here under `slug`, this crate's own default
            // feature, since only `components::button::emit_chrome`'s own
            // low-level API genuinely forks by it).
            disabled_stroke_color(
                style.idle_stroke,
                fill_color,
                visible_fill,
                backdrop,
                input.blend_space,
                StrokeDrawShape::Combined,
            ),
            disabled_dim(label, visible_fill, backdrop, input.blend_space),
            fill_color,
            style.idle_stroke,
            label,
        );
    }

    let armed_here = input.armed;
    let hovered_here = input.hovered;
    let active_pair = armed_here.then(|| input.resolved.active_colors()).flatten();
    let hover_pair = hovered_here
        .then(|| input.resolved.hover_colors())
        .flatten();

    // The pinned hover recipes supply a base for both channels, including
    // while armed. Their CSS alpha replaces the WGPU token alpha.
    let dark_mix = theme.tokens.input_idle_fill_opacity;
    // A keyboard-highlighted Command item uses the default hover recipe.
    let highlighted = input.highlighted && active_pair.is_none() && hover_pair.is_none();
    let (fallback_fill, stroke_color, fallback_label) = match (hovered_here || highlighted, variant)
    {
        (true, ThemeButtonVariant::Destructive) if !sized => (
            // The dark:bg-destructive/60 utility follows the equally
            // specific hover utility in the compiled CSS.
            theme
                .tokens
                .destructive
                .with_alpha(0.9)
                .lerp(theme.tokens.destructive.with_alpha(0.6), dark_mix),
            style.idle_stroke,
            style.idle_label,
        ),
        (true, ThemeButtonVariant::Ghost) if !sized || grouped => (
            crate::theme::css_neutral_fill(
                theme
                    .tokens
                    .accent
                    .with_alpha(1.0)
                    .lerp(theme.tokens.accent.with_alpha(0.5), dark_mix),
                input.backdrop,
                input.blend_space,
            ),
            style.idle_stroke,
            theme.tokens.accent_foreground.with_alpha(1.0),
        ),
        // For the other variants, an authored hover color uses idle
        // fallbacks unless an active override also applies (#294, #359).
        _ if active_pair.is_some()
            || (hover_pair.is_none() && (hovered_here || armed_here || highlighted)) =>
        {
            (style.active_fill, style.active_stroke, style.active_label)
        }
        _ => (style.idle_fill, style.idle_stroke, style.idle_label),
    };
    let (active_bg, active_fg) = active_pair.unwrap_or((None, None));
    let (hover_bg, hover_fg) = hover_pair.unwrap_or((None, None));
    let fill = active_bg
        .or(hover_bg)
        .map_or(fallback_fill, |role| color_role_fill(role, theme));
    let label_color = active_fg
        .or(hover_fg)
        .map_or(fallback_label, |role| color_role_foreground(role, theme));

    (
        style,
        fill,
        stroke_color,
        label_color,
        fill,
        stroke_color,
        label_color,
    )
}

/// Intrinsic content dimensions used for both measuring and painting.
struct SizedButton {
    metrics: mikui_style::button::ButtonMetrics,
    width: f32,
    label_width: f32,
    start: f32,
    end: f32,
    inline_bias: f32,
}

impl SizedButton {
    fn new(
        details: &mikui_runtime::ButtonDetails,
        label: &str,
        style: &ResolvedStyle,
        measure: &WgpuLeafMeasure<'_>,
    ) -> Option<Self> {
        let size = details.size.map(mikui_runtime::ButtonSize::as_str);
        let metrics = mikui_style::button::sized(size, details.has_adornments())?;
        let label_width = if label.is_empty() {
            0.0
        } else {
            measure
                .measure_sized_text(
                    label,
                    metrics.font_size,
                    metrics.line_height,
                    TextAlign::Start,
                    None,
                    if metrics.font_weight == 400 || style.font_normal {
                        FontWeight::Regular
                    } else {
                        FontWeight::Medium
                    },
                )
                .size
                .width
        };
        let gap = if label.is_empty() {
            0.0
        } else {
            metrics.gap as f32
        };
        let adornment = metrics.icon as f32 + gap;
        let start = if details.has_start() { adornment } else { 0.0 };
        let end = if details.has_end() { adornment } else { 0.0 };
        let padding_start = metrics.padding_for(details.has_start()) as f32;
        let padding_end = metrics.padding_for(details.has_end()) as f32;
        let width = if metrics.square {
            metrics.height as f32
        } else {
            let border = (2 * metrics.border) as f32;
            border + label_width + start + end + padding_start + padding_end
        };
        Some(Self {
            metrics,
            width,
            label_width,
            start,
            end,
            inline_bias: (padding_start - padding_end) / 2.0,
        })
    }

    /// Another icon side for a square button, which keeps its width.
    fn set_icon(&mut self, icon: u32) {
        let more = icon as f32 - self.metrics.icon as f32;
        for side in [&mut self.start, &mut self.end] {
            if *side > 0.0 {
                *side += more;
            }
        }
        self.metrics.icon = icon;
    }

    /// The icon's box, its top on a pixel row of the device as the browser's.
    fn adornment_rect(&self, x: f32, rect: Rect, ratio: f32) -> Rect {
        let size = self.metrics.icon as f32;
        let top = ((rect.center().y - size / 2.0) * ratio).round() / ratio;
        Rect::new(Point::new(x, top), Size::new(size, size))
    }
}

/// Apply an enabled control's shared colour presentations to its `[fill,
/// stroke, label]`, reporting which of them were replaced. A `hover:` colour
/// of the control's own class stays, as in the Web renderer.
pub(crate) fn shared_colors(
    ctx: &crate::bridge::WgpuRenderCtx<'_>,
    id: NodeId,
    [fill, stroke, label]: [&mut Color; 3],
) -> [bool; 3] {
    use mikui_style::element::{Foreground, HoverFill, HoverForeground};
    let (tree, theme) = (ctx.tree, ctx.theme);
    let composite = |color: Color, under: Color| {
        if color.a == 0.0 {
            return color;
        }
        // The linear-light approximation holds for greys; a coloured fill
        // over an opaque ground is composited per channel.
        let channels = [color.r, color.g, color.b];
        let grey = channels.iter().all(|c| (c - color.r).abs() < 0.1);
        if !grey && under.a >= 1.0 {
            crate::theme::srgb_over(color, under)
        } else {
            crate::theme::css_neutral_fill(color, under, ctx.blend_space)
        }
    };
    let mut replaced = [false; 3];
    let own_hover = tree.get(id).and_then(|node| node.resolved.hover.as_ref());
    let own_hover_label = own_hover.is_some_and(|hover| hover.foreground.is_some());
    let own_hover_fill = own_hover.is_some_and(|hover| hover.background.is_some());
    let hovered = crate::components::hover::within(tree, ctx.hovered_node, id);
    // A pressed toggle keeps its own ink at rest.
    let pressed = tree
        .presentation::<mikui_core::components::element_command::ButtonState>(id)
        .is_some_and(|state| state.pressed == Some(true));
    if let Some(color) = tree
        .presentation::<Foreground>(id)
        .filter(|_| !pressed && !(hovered && own_hover_label))
    {
        *label = preformatted::color(color.0, theme);
        replaced[2] = true;
    }
    let hover_fill = tree.presentation::<HoverFill>(id);
    if hovered {
        if let Some(color) = tree
            .presentation::<HoverForeground>(id)
            .filter(|_| !own_hover_label)
        {
            *label = preformatted::color(color.0, theme);
            replaced[2] = true;
        }
        if let Some(paint) = hover_fill.filter(|_| !own_hover_fill) {
            *fill = composite(preformatted::color(paint.0, theme), ctx.current_background);
            replaced[0] = true;
        }
    }
    // A control that is never filled, which a theme whose hover colour happens
    // to be transparent does not ask for.
    if hover_fill == Some(&HoverFill::NONE) && !(hovered && own_hover_fill) {
        (*fill, *stroke) = (Color::TRANSPARENT, Color::TRANSPARENT);
        (replaced[0], replaced[1]) = (true, true);
    }
    // Translucent text, blended over its ground as CSS does.
    if tree.presentation::<Foreground>(id).is_some() && label.a < 1.0 {
        let under = crate::theme::srgb_over(*fill, ctx.current_background);
        *label = crate::theme::srgb_over(*label, under);
        replaced[2] = true;
    }
    replaced
}

/// Renders [`mikui_runtime::NodeKind::Button`] — resolves its colors via
/// [`resolve_button_colors`] (#589), then paints them.
#[allow(clippy::too_many_arguments)]
fn render_button(
    node: &mikui_runtime::Node,
    button: &mikui_runtime::ButtonProps,
    ctx: &mut WgpuRenderCtx<'_>,
    measure: &WgpuLeafMeasure<'_>,
    rect: Rect,
    layouts: &mut Vec<NodeLayout>,
    edges: button_group::Edges,
    parent_rect: Option<Rect>,
    trailing: Option<(mikui_runtime::view_geometry::InlineEndContent, Rect)>,
) {
    let grouped = mikui_core::components::input_group::slot_parent(ctx.tree, node).is_some();
    // A grouped action squeezed to no width has nothing to paint or hit. Text
    // treats a zero width as unlimited, so the label would otherwise spill
    // over whatever sits beside the group.
    if grouped && rect.size.width < 1.0 {
        layouts.push(NodeLayout {
            node: node.id,
            rect,
        });
        return;
    }
    use mikui_core::components::calendar as calendar_model;
    let calendar_day = calendar_model::has_token(node, calendar_model::DAY);
    let booked = calendar_day && calendar_model::has_token(node, "calendar-unavailable");
    let theme = ctx.theme;
    let variant = map_button_variant(button.variant);
    let details = button.details.as_deref();
    let mut sized = details
        .and_then(|details| SizedButton::new(details, &button.label, &node.resolved, measure));
    if let Some((parts, icon)) = sized.as_mut().zip(
        ctx.tree
            .presentation::<mikui_style::element::ButtonIconSize>(node.id),
    ) {
        parts.set_icon(icon.0);
    }
    let (
        mut style,
        mut fill,
        mut stroke_color,
        mut label_color,
        mut base_fill,
        mut base_stroke,
        mut base_label,
    ) = button_colors(
        theme,
        variant,
        ButtonSize::Default,
        ButtonColorInput {
            resolved: &node.resolved,
            disabled: button.disabled,
            hovered: ctx.hovered_node == Some(node.id),
            armed: ctx.armed_node == Some(node.id),
            highlighted: ctx.highlighted_node == Some(node.id),
            backdrop: ctx.current_background,
            blend_space: ctx.blend_space,
        },
        grouped,
        sized.is_some(),
    );
    if let Some(parts) = &sized {
        style.corner_radius = parts
            .metrics
            .radius_cap
            .map_or(theme.tokens.spacing.radius_relaxed, |cap| {
                theme.tokens.spacing.radius_card.min(cap as f32)
            });
        style.label_style.font_size_px = parts.metrics.font_size;
        style.label_style.line_height_px = parts.metrics.line_height;
    }
    if node.resolved.font_normal {
        style.label_style.weight = FontWeight::Regular;
    }
    if details.is_some_and(|d| d.rounded) {
        style.corner_radius = rect.size.height / 2.0;
    }
    let bubble = conversation::bubble_colors(ctx, node);
    if let Some((bubble_fill, ink, radius, border)) = bubble {
        let hover = ctx.hovered_node == Some(node.id) && !button.disabled;
        fill = if hover {
            bubble_fill.lerp(theme.tokens.primary, 0.08)
        } else {
            bubble_fill
        };
        base_fill = fill;
        label_color = ink;
        base_label = ink;
        stroke_color = border.unwrap_or(Color::TRANSPARENT);
        base_stroke = stroke_color;
        style.corner_radius = radius;
        style.label_style.weight = FontWeight::Regular;
    }
    let mut day_radii = None;
    let mut range_back = None;
    if calendar_day {
        let selected = calendar_model::has_token(node, "calendar-selected");
        let middle = calendar_model::has_token(node, "calendar-range-middle");
        let dated = calendar_model::has_token(node, "calendar-today");
        let today = dated && !selected && !middle;
        let start = calendar_model::has_token(node, "calendar-range-start");
        let end = calendar_model::has_token(node, "calendar-range-end");
        // A disabled button's own colours come dimmed; a day dims its own.
        (fill, label_color) = (base_fill, base_label);
        if middle || today {
            fill = theme.tokens.muted;
            label_color = theme.tokens.surface_foreground;
        }
        let quiet = button.disabled || calendar_model::has_token(node, "calendar-outside");
        if quiet && !selected && !middle {
            label_color = theme.tokens.muted_foreground;
        }
        let small = theme.tokens.spacing.radius_card;
        let mut radius = if today || start || end {
            small
        } else {
            theme.tokens.spacing.radius_relaxed
        };
        if middle {
            radius = 0.0;
        }
        let mut radii = CornerRadii::all(radius);
        if selected || middle {
            // Either end of its week is rounded on that side.
            let (first, last) = calendar::week_ends(ctx.tree, node);
            if first {
                (radii.top_left, radii.bottom_left) = (small, small);
            }
            if last {
                (radii.top_right, radii.bottom_right) = (small, small);
            }
        }
        day_radii = Some(radii);
        if dated && selected && !start && !end {
            // Today's cell stays filled, square, behind its own selection.
            range_back = Some(CornerRadii::all(0.0));
        }
        if start || end {
            // Today's cell is square behind its selection.
            let round = if dated { 0.0 } else { small };
            // Behind a range of one day, only the far side is rounded.
            let (left, right) = if end { (0.0, round) } else { (round, 0.0) };
            range_back = Some(CornerRadii {
                top_left: left,
                top_right: right,
                bottom_right: right,
                bottom_left: left,
            });
        }
        if button.disabled {
            // The cell and its button each fade a disabled day; one marked
            // unavailable fades its button only. Today's fill is the cell's.
            let (group, ink) = match (booked, today) {
                (true, true) => (1.0, 0.5),
                (true, false) => (0.5, 1.0),
                (false, true) => (0.5, 0.5),
                (false, false) => (0.25, 1.0),
            };
            let under = ctx.current_background;
            let cell = crate::theme::srgb_over(fill, under);
            let text = crate::theme::srgb_over(label_color.multiply_alpha(ink), cell);
            label_color = crate::theme::srgb_over(text.multiply_alpha(group), under);
            if fill.a > 0.0 {
                fill = crate::theme::srgb_over(cell.multiply_alpha(group), under);
            }
        }
        (base_fill, base_label) = (fill, label_color);
        style.label_style.weight = FontWeight::Regular;
        style.label_style.font_size_px = 14.0;
        style.label_style.line_height_px = 18.0;
    }
    // Shared colour presentations replace the variant's own.
    if !button.disabled {
        let [filled, stroked, labelled] = shared_colors(
            ctx,
            node.id,
            [&mut fill, &mut stroke_color, &mut label_color],
        );
        if filled {
            base_fill = fill;
        }
        if stroked {
            base_stroke = stroke_color;
        }
        if labelled {
            base_label = label_color;
        }
    }
    let inline = details.and_then(|d| d.size) == Some(mikui_runtime::ButtonSize::Inline);
    if inline {
        style.label_style.weight = FontWeight::Regular;
    }
    let focused = !button.disabled && ctx.focused_node == Some(node.id);
    // A Breadcrumb link is a plain link: it takes the browser's own outline.
    // Another button in a Breadcrumb keeps the Button's ring.
    let plain_link = variant == ThemeButtonVariant::Link
        && details.is_some_and(|details| details.href.is_some())
        && node
            .parent
            .is_some_and(|parent| data_slot(ctx.tree, parent) == Some("breadcrumb-item"));
    if focused && sized.is_some() && !plain_link {
        stroke_color = if attribute(ctx.tree, node.id, "data-focus-border") == Some("ring") {
            theme.tokens.primary_ring
        } else {
            style.focus_ring_color
        };
    }
    let hit_rect = rect;
    let mut rect = rect;
    if !button.disabled && sized.is_some() && ctx.armed_node == Some(node.id) {
        rect.origin.y += mikui_style::button::ACTIVE_OFFSET as f32;
    }

    // #533: a disabled button on a pipeline with layer support paints its *enabled*-look
    // chrome into an offscreen layer instead of baking a dimmed color
    // directly into the Quad/Text below — the structural fix issue #533's
    // own "Corrected model" section proposes, over continuing to patch
    // `disabled_dim`/`disabled_stroke_color`'s per-primitive formulas.
    // Encoded targets support an Outline layer as well. Keep the label and
    // its bitmap halo together with the fill and stroke so a single opacity
    // blend sees the live backdrop behind all of them.
    let use_layer = button.disabled
        && !calendar_day
        && (ctx.supports_disabled_layers
            || (ctx.blend_space == BlendSpace::SrgbDirect
                && variant == ThemeButtonVariant::Outline));
    // #533 review round 2 (Finding 1): a disabled button with no layer
    // capability still needs a *correct* group opacity — including at the
    // fill/stroke AA inner transition, where `quad_color` (`ui_triangles.wgsl`)
    // linearly interpolates between whatever two colors `fill`/`stroke_color`
    // carry. Baking two *separately* dimmed endpoints there and letting that
    // interpolation run between them is wrong: dimming is not distributive
    // over the interpolation (the review's own repro — a 1px translucent
    // border sampled at a fractional coordinate lands at byte ~204 instead
    // of the correct ~221).
    //
    // On `BlendSpace::SrgbDirect` specifically — the browser/WebGPU-canvas
    // target, which blends through `fs_ui_triangles_encode_srgb` directly
    // in sRGB-encoded space (`embedded.rs`'s own `EmbeddedColorSpace::EncodedUnorm`
    // doc) — this is fixed exactly, with no extra GPU pass, by painting the
    // Quad at its real *enabled* colors (`base_fill`/`base_stroke`, already
    // resolved above) and scaling the *already-composited* final alpha by
    // `DISABLED_CSS_ALPHA_FACTOR` via the existing per-primitive opacity
    // mechanism (#267's `Vertex::opacity`) instead of pre-dimming either
    // endpoint. This is algebraically exact: for any source color/alpha
    // `(c, a)` composited by direct-sRGB alpha blending over a backdrop
    // `bg`, scaling the source alpha to `k*a` before one blend
    // (`c*(k*a) + bg*(1-k*a)`) is identical to compositing fully first and
    // *then* lerping the result `k` of the way back toward `bg`
    // (`k*(c*a+bg*(1-a)) + (1-k)*bg`, the exact same expression after
    // expanding) — i.e. exactly shadcn's own `disabled:opacity-50` group-
    // opacity semantics, matching `disabled_dim`'s own "always direct
    // sRGB" step, and matching what `DisabledLayerCompositor` does for the
    // native layer-capable path via a real second texture (#533's own
    // "Corrected model"), but without needing one. The GPU's blend-over
    // reads whatever is *really* behind this Quad, pixel-for-pixel, at
    // draw time — more accurate than `disabled_dim`'s `backdrop` parameter
    // (a single flat `Color` approximation), and exact even where
    // `quad_color`'s own `t` is fractional (the AA inner edge the review
    // flagged), since the shader now computes the real enabled-look
    // stroke-over-fill mix *before* this scaling, not after dimming each
    // endpoint separately.
    //
    // `BlendSpace::Linear` (a native, non-layer-capable caller) does not
    // get this treatment: its own blend-over lerps in *linear* light, not
    // direct sRGB, so the identity above does not hold there — see this
    // PR's own "#533 review round 2" body heading for that disclosed,
    // pre-existing limitation. Those paths, and every enabled button, keep
    // painting `fill`/`stroke_color` exactly as before.
    //
    // #533 review round 8: the Quad below never actually paints at
    // `style.stroke_width` — it clamps to a minimum 1px hairline
    // (`effective_stroke_width` just below), same as every other bordered
    // primitive in this crate (a border that's merely "thin" still has to
    // rasterize as a real, visible line). Gating this decision on the
    // *unclamped* `style.stroke_width` instead let a custom theme with
    // `stroke_width_hairline: 0.0` fall through to the old, buggy
    // CPU-pre-dimmed path below while still painting a real, visible 1px
    // border at the AA-mix-order bug's own inner transition — the bug this
    // whole `use_shader_group_opacity` branch exists to fix. Both
    // decisions must read the same width the Quad itself will actually
    // draw.
    let effective_stroke_width = style.stroke_width.max(1.0);
    // Also gated on the variant actually carrying a visible border
    // (`base_stroke.a > 0.0 && effective_stroke_width > 0.0`): a borderless
    // fill only ever hits `quad_color`'s `aa_mode == 1.0` path, which has
    // no second color to mix in-shader at all — `disabled_dim`'s existing
    // CPU-baked formula is already exactly correct there (no AA-mix-order
    // bug is reachable without a stroke to mix against), and several
    // existing tests (`shadcn-parity`'s own `disabled_default_button_*`
    // fixtures) assert that a disabled `Quad`'s own `fill` field already
    // carries the final, dimmed byte value directly — reusable, provably
    // equivalent CPU state this fix has no reason to disturb for a variant
    // it was never about. `effective_stroke_width` is clamped to at least
    // `1.0` (see above), so this second condition is never the one doing
    // the real exclusion in practice — `base_stroke.a > 0.0` alone is what
    // tells a genuinely borderless variant (`Default`/`Destructive`'s own
    // `Color::TRANSPARENT` idle/active stroke) apart from Outline's; kept
    // anyway so a future variant that legitimately paints zero-width (no
    // border *drawn* at all, not merely a hairline) stays excluded too.
    let use_shader_group_opacity = button.disabled
        && !calendar_day
        && !use_layer
        && ctx.blend_space == BlendSpace::SrgbDirect
        && base_stroke.a > 0.0
        && effective_stroke_width > 0.0;
    let (quad_fill, quad_stroke) = if use_layer || use_shader_group_opacity {
        (base_fill, base_stroke)
    } else {
        (fill, stroke_color)
    };
    let use_label_layer = use_shader_group_opacity && base_fill.a <= 0.0;
    let text_color = if use_layer || use_label_layer {
        base_label
    } else {
        label_color
    };
    // #533 review round 9: computed here, *before* `push_layer`, rather
    // than right before `ctx.scene.text` below (where it used to live) —
    // the layer's own bounds must cover everything this button paints,
    // not just its layout `rect`. `label_height` is the label's own
    // `line_height_px`, not `rect.size.height`; a custom theme with a
    // `button_height` shorter than the font's real line height (or simply
    // a larger font) makes `label_rect` extend above and below `rect`.
    // Before this fix, `push_layer(rect)` sized the offscreen layer (and
    // `render::layer_scissor`'s own composite scissor/backdrop snapshot,
    // which only pads `rect` by one physical pixel) to the button's
    // layout bounds alone — a real native regression: the *enabled*
    // button paints the overflowing glyph pixels fine (no layer involved
    // at all), but the *disabled* compositor only read back pixels inside
    // (`rect` + 1px), silently losing whatever glyph ink actually spilled
    // further than that.
    let toned = ctx
        .tree
        .presentation::<mikui_style::element::HoverForeground>(node.id)
        .is_some();
    let text_color =
        if inline && !toned && !button.disabled && button.variant == ButtonVariant::Link {
            let colors = mikui_style::button::colors("link", false, true);
            let paint = if ctx.hovered_node == Some(node.id) {
                colors.hover
            } else {
                colors.idle
            };
            crate::theme::recipe_color(paint.text, &theme.tokens)
        } else {
            text_color
        };
    let label_style = TextStyle {
        color: text_color,
        align: TextAlign::Center,
        ..style.label_style
    };
    let label_height = label_style.line_height_px;
    let label_rect = Rect::new(
        Point::new(
            rect.origin.x,
            rect.origin.y + (rect.size.height - label_height) * 0.5,
        ),
        Size::new(rect.size.width, label_height),
    );
    if use_layer {
        // `rect.union(label_rect)`, not `rect` alone — see this block's
        // own comment just above. The Quad/stroke below still paint at
        // `rect` itself, unchanged: only the *layer's own bounds* (what
        // the compositor allocates, snapshots, and composites back) need
        // to grow; nothing about where the button's own chrome is drawn
        // does.
        ctx.scene.push_layer(rect.union(label_rect));
    }
    if use_shader_group_opacity {
        ctx.scene.push_transform(NodeTransform {
            pivot: rect.origin,
            rotation: 0.0,
            scale: 1.0,
            opacity: DISABLED_CSS_ALPHA_FACTOR,
        });
    }

    let corner_radii = day_radii.unwrap_or_else(|| edges.radii(style.corner_radius));
    if let Some(back) = range_back {
        ctx.scene.quad(Quad {
            rect,
            fill: theme.tokens.muted,
            corner_radii: back,
            stroke: None,
        });
    }
    let chrome = edges.chrome(
        rect,
        if quad_stroke.a > 0.0 {
            effective_stroke_width
        } else {
            0.0
        },
    );
    if chrome != rect {
        ctx.scene.push_clip(rect);
    }
    // With no idle border, or with the focus one, the fill stops inside it. A
    // bubble has its fill up to its edge.
    if sized.is_some()
        && !grouped
        && !calendar_day
        && bubble.is_none()
        && (base_stroke.a <= 0.0 || focused)
    {
        crate::components::clipped_button_box(
            ctx.scene,
            chrome,
            corner_radii,
            quad_fill,
            Stroke {
                color: quad_stroke,
                width: effective_stroke_width,
            },
        );
    } else {
        ctx.scene.quad(Quad {
            rect: chrome,
            fill: quad_fill,
            corner_radii,
            // A day has no border.
            stroke: (!calendar_day).then_some(Stroke {
                color: quad_stroke,
                width: effective_stroke_width,
            }),
        });
    }
    if chrome != rect {
        ctx.scene.pop_clip();
    }
    if use_shader_group_opacity {
        ctx.scene.pop_transform();
    }

    // #388: the real keyboard Tab-focus cycle (`WgpuApp::apply_tab_press`)
    // threads its current node through `ctx.focused_node`, same pattern as
    // `hovered_node`/`armed_node` above — paint the variant's own
    // `focus_ring_color`, at the shadcn `ring/50` halo alpha
    // (`FOCUS_RING_HALO_ALPHA`, #480), flush outside the button exactly
    // the way `components::button::button_with`'s caller-supplied
    // `focused` flag already does (`emit_focus_ring`), just driven by
    // this real signal instead. A disabled button is never in the Tab order
    // (`WgpuApp::focus_order` checks `ButtonProps::disabled` directly), but
    // the check is kept here too so this paint path can never show a ring a
    // disabled button structurally cannot have focused in the first place.
    if focused {
        let ring = if sized.is_some() {
            sized_focus_ring(theme, button.variant.as_str(), inline)
        } else {
            style.focus_ring_color.multiply_alpha(FOCUS_RING_HALO_ALPHA)
        };
        let ring = crate::components::halo_color(ring, ctx.current_background, ctx.blend_space);
        if plain_link {
            emit_link_outline(ctx.scene, rect, ring);
        } else {
            crate::components::emit_focus_ring_with_radii(ctx.scene, rect, corner_radii, ring);
        }
    }

    if use_label_layer {
        ctx.scene.push_layer(rect.union(label_rect));
    }
    // A grouped action's label never paints beyond the action's own width.
    if grouped {
        ctx.scene.push_clip(Rect::new(
            Point::new(rect.origin.x, label_rect.origin.y),
            Size::new(rect.size.width, label_rect.size.height),
        ));
    }
    if calendar_day {
        // A note's opacity is composited on the cell as CSS does.
        let cell = crate::theme::srgb_over(quad_fill, ctx.current_background);
        let note = crate::theme::css_neutral_fill(
            label_style.color.multiply_alpha(0.7),
            cell,
            ctx.blend_space,
        );
        calendar::day_label(ctx.scene, rect, &button.label, label_style, note, booked);
    } else if let (Some(details), Some(parts)) = (details, sized) {
        let rtl = ctx.tree.direction(node.id) == mikui_runtime::Direction::Rtl;
        let indicator = match &node.kind {
            NodeKind::Custom { props, .. } if props["composed"] == true => {
                mikui_core::components::disclosure::leading_indicator(props)
            }
            _ => None,
        };
        let extra = indicator
            .as_ref()
            .map_or(0.0, |_| (parts.metrics.icon + parts.metrics.gap) as f32);
        let (end_width, padding_reduction) = trailing.map_or((0.0, 0.0), |(end, bounds)| {
            (
                bounds.size.width + end.gap as f32,
                end.padding_reduction as f32,
            )
        });
        let left = if rtl {
            parts.end + end_width
        } else {
            parts.start + extra
        };
        let content_width = parts.start + parts.label_width + parts.end + extra + end_width;
        let bias = parts.inline_bias + padding_reduction / 2.0;
        let bias = if rtl { -bias } else { bias };
        let between = node.resolved.justify_between;
        let align_start = between
            || node
                .class
                .raw()
                .split_whitespace()
                .any(|token| token == "justify-start");
        let start_pad = 1.0
            + if details.has_start() || indicator.is_some() {
                parts.metrics.icon_padding
            } else {
                parts.metrics.padding
            } as f32;
        let content_x = if align_start {
            if rtl {
                rect.width_end() - content_width - start_pad
            } else {
                rect.origin.x + start_pad
            }
        } else {
            rect.origin.x + (rect.size.width - content_width) / 2.0 + bias
        };
        let text_x = content_x + left;
        if let Some(indicator) = indicator {
            let x = if rtl {
                content_x + content_width - parts.metrics.icon as f32
            } else {
                content_x
            };
            icon::render_document(
                &indicator,
                ctx.scene,
                parts.adornment_rect(x, rect, ctx.registry.device_pixel_ratio),
                text_color,
            );
        }
        if !button.label.is_empty() {
            let link_hovered = !button.disabled
                && !inline
                && button.variant == ButtonVariant::Link
                && ctx.hovered_node == Some(node.id);
            crate::components::underline::label(
                ctx,
                Text {
                    rect: Rect::new(
                        Point::new(text_x, label_rect.origin.y),
                        Size::new(parts.label_width, label_height),
                    ),
                    content: button.label.clone(),
                    style: label_style,
                },
                ctx.tree
                    .presentation::<mikui_style::element::Underline>(node.id)
                    .copied()
                    .or(link_hovered.then_some(mikui_style::button::LINK_UNDERLINE)),
            );
        }
        for (position, icon) in [
            (
                mikui_runtime::ButtonIconPosition::Start,
                &details.leading_icon,
            ),
            (
                mikui_runtime::ButtonIconPosition::End,
                &details.trailing_icon,
            ),
        ] {
            let start = position == mikui_runtime::ButtonIconPosition::Start;
            let icon_x = if !start && between {
                let end_pad = if details.has_end() {
                    parts.metrics.icon_padding
                } else {
                    parts.metrics.padding
                } as f32
                    + 1.0
                    + end_width
                    - padding_reduction;
                if rtl {
                    rect.origin.x + end_pad
                } else {
                    rect.width_end() - end_pad - parts.metrics.icon as f32
                }
            } else if start != rtl {
                content_x + if start { extra } else { end_width }
            } else {
                text_x + parts.label_width + parts.metrics.gap as f32
            };
            let icon_rect = parts.adornment_rect(icon_x, rect, ctx.registry.device_pixel_ratio);
            if details.loading == Some(position) {
                crate::components::spinner::paint(ctx, icon_rect, text_color);
            } else if let Some(icon) = icon {
                icon::render_document(icon, ctx.scene, icon_rect, text_color);
            }
        }
    } else {
        ctx.scene.text(Text {
            rect: label_rect,
            content: button.label.clone(),
            style: label_style,
        });
    }
    if let Some(text) = details.and_then(|details| details.end_text.as_ref()) {
        let inset = 8.0;
        let rtl = ctx.tree.direction(node.id) == mikui_runtime::Direction::Rtl;
        ctx.scene.text(Text {
            rect: Rect::new(
                Point::new(rect.origin.x + inset, label_rect.origin.y),
                Size::new((rect.size.width - 2.0 * inset).max(0.0), label_height),
            ),
            content: text.clone(),
            style: TextStyle {
                color: theme.tokens.muted_foreground,
                align: if rtl {
                    TextAlign::Start
                } else {
                    TextAlign::End
                },
                font_size_px: 12.0,
                ..label_style
            },
        });
    }
    if grouped {
        ctx.scene.pop_clip();
    }
    if use_layer || use_label_layer {
        ctx.scene.pop_layer();
    }

    let rect = hit_rect;
    // The touch target (#186) is widened to the platform's minimum
    // size, independent of the painted `rect` — the layout size stays
    // untouched; the visible button doesn't need to grow for its tap area
    // to meet a touch-friendly floor. This is registered as the exact
    // silhouette's unchanged hit entry (same `rect`/`corner_radii` as
    // before #186 — a click in the chamfered-off rounded corner still
    // misses, matching what's actually painted) *plus* zero or more plain
    // rectangular padding-strip entries tiling the ring between `rect` and
    // the widened target, for the same `node`/`action` (#176 Codex round:
    // a single rounded rect sized to the wider target can't represent
    // this — growing `corner_radii` to match only one axis (here,
    // vertical-only, since the width floor already clears the target)
    // drags the exclusion circle's center off the original silhouette,
    // which both re-admits clicks in the real rounded-off corner and, in
    // the other direction, rejects clicks in the padding strip near a
    // corner. Plain rectangles have no visual counterpart, so they need
    // no rounding at all — see `touch_target_padding_strips`).
    ctx.hits.push(HitTestEntry {
        rect,
        node: node.id,
        action: if button.disabled {
            None
        } else {
            button.on_press
        },
        disabled: button.disabled,
        corner_radii,
        clip_rect: None,
        rounded_clip: None,
        value_rect: None,
        transform: None,
    });
    if !button.disabled {
        let hit_rect = if grouped {
            // Grow only to the 36px editor row height, vertically. Sideways
            // growth would take hits from the editor and add-ons next to it.
            // Never past the row itself: a shorter row (a `h-8` textarea) sits
            // flush against its neighbour, and the strip would win the tap.
            let extra = ((INPUT_GROUP_ROW_HEIGHT_PX - rect.size.height) * 0.5).max(0.0);
            let (mut top, mut bottom) = (rect.origin.y - extra, rect.height_end() + extra);
            if let Some(row) = parent_rect {
                top = top.max(row.origin.y);
                bottom = bottom.min(row.height_end());
            }
            Rect::new(
                Point::new(rect.origin.x, top.min(rect.origin.y)),
                Size::new(
                    rect.size.width,
                    bottom.max(rect.height_end()) - top.min(rect.origin.y),
                ),
            )
        } else {
            let hit_rect =
                rect.expand_to_min_size(Size::new(MIN_TOUCH_TARGET_PX, MIN_TOUCH_TARGET_PX));
            edges.constrain(rect, hit_rect)
        };
        for padding in touch_target_padding_strips(rect, hit_rect)
            .into_iter()
            .flatten()
        {
            ctx.hits.push(HitTestEntry {
                rect: padding,
                node: node.id,
                action: button.on_press,
                disabled: false,
                corner_radii: CornerRadii::all(0.0),
                clip_rect: None,
                rounded_clip: None,
                value_rect: None,
                transform: None,
            });
        }
    }
    layouts.push(NodeLayout {
        node: node.id,
        rect,
    });
}

/// Renders [`mikui_runtime::NodeKind::TextField`] (#312): `mikui-graphics` as a
/// *renderer of the contract's representation*, reusing the exact
/// caret/selection/placeholder chrome [`crate::components::text_field_editable`]
/// (#185) already painted — now driven by the node's own
/// `value`/`caret`/`anchor`, via a transient [`crate::text_edit::TextEditState`]
/// built fresh each frame (`TextEditState::from_parts`), instead of a
/// caller-owned state the walker had no way to reach before this
/// promotion. The caret paints only while this node is the tree's
/// [`AppTree::focused_text_field`] — an unfocused field renders its
/// value/selection with no caret, matching a real `<input>` that has lost
/// focus. `invalid` gets its own destructive-stroke chrome
/// ([`WgpuTheme::input_invalid`]) regardless of focus; `disabled` dims
/// fill/stroke/text/caret by [`DISABLED_ALPHA_FACTOR`] — `render_button`'s
/// own disabled dimming moved to a separate, sRGB-correct helper (#506:
/// [`crate::components::disabled_dim`]), which this field-chrome path
/// doesn't share — and leaves a non-activating hit blocker (never
/// focusable), same shape as a disabled `Button`'s hit entry. #359: while
/// focused, a
/// class-declared `focus:` override (`ResolvedStyle::focus_colors`) wins
/// over the theme's own built-in focus look, the same way #294's `hover:`
/// override wins in `render_button`.
/// What [`resolve_text_field_style`] needs about a particular
/// [`mikui_runtime::NodeKind::TextField`] and the frame it's painting into
/// (#589) — bundled for the same `clippy::too_many_arguments` reason as
/// [`ButtonColorInput`]. `focused` is the caller's own
/// `!disabled && tree.focused_text_field() == Some(node.id)` check (#312) —
/// deliberately *not* resolved inside this struct/function, since that
/// needs a live `&AppTree` + this node's id, which a context-free pure
/// resolver has no business reaching for; both `render_text_field` and
/// `crate::conformance`'s snapshot builder compute it the identical way at
/// their own call site instead.
pub(crate) struct TextFieldStyleInput<'a> {
    pub resolved: &'a ResolvedStyle,
    pub invalid: bool,
    pub disabled: bool,
    pub focused: bool,
    pub viewport_width: f32,
    pub blend_space: BlendSpace,
    pub backdrop: Color,
    /// The text colour of an ancestor, over the theme's own.
    pub inherited: Option<Color>,
}

/// Resolves a [`mikui_runtime::NodeKind::TextField`]'s full chrome
/// (fill/stroke/text/caret color, corner radius, text style) for the
/// current frame (#589, promoted from `render_text_field`'s own inline
/// logic for the same "one source of truth" reason as
/// [`resolve_button_colors`]).
///
/// Returns `(style, base_style)` (#558 vibrancy review round 8, extending
/// round 6's own audit beyond `Button`): `style` is this function's
/// original single-`InputStyle` result (dimmed by
/// [`DISABLED_ALPHA_FACTOR`] when disabled, unchanged otherwise);
/// `base_style` is the same resolution with disabled-dimming never
/// applied — equal to `style` whenever `input.disabled` is `false`.
/// `render_text_field` paints `base_style`'s colors instead of `style`'s
/// own when it pushes a [`Scene::push_layer`] span, for the same reason
/// [`resolve_button_colors`]'s own `base_fill`/`base_stroke`/`base_label`
/// exist: baking the dim into the fill/stroke/text/caret independently
/// and letting each blend against whatever's already painted compounds
/// coverage wherever they overlap (a `TextField`'s value text over its
/// own fill), instead of applying the group's opacity once.
pub(crate) fn resolve_text_field_style(
    theme: &WgpuTheme,
    input: TextFieldStyleInput<'_>,
) -> (InputStyle, InputStyle) {
    // #437: resolved against the real viewport width this frame is laying
    // out against, not always the desktop (`md:text-sm`) branch — matching
    // whatever width `WgpuLeafMeasure::measure_text_field` reserved this
    // node's box against.
    // #546: the idle fill's correct alpha depends on which `BlendSpace`
    // this frame's actual render target composites in, *and* on the real
    // backdrop this field paints on top of (`input_resolve`'s own doc
    // comment) — `input.blend_space` is this walk's real answer
    // (`WalkOptions::blend_space`, threaded from `EmbeddedRenderer::
    // color_space` on the browser-canvas path), and `input.backdrop` is
    // the real ambient ancestor fill (bare page, or a `Card`'s own fill
    // when this field is nested in one — the same cascade
    // `render_card`/`render_view` already maintain for disabled-dimming,
    // #506). Neither is always `BlendSpace::Linear`/`tokens.surface`.
    let backdrop = input.backdrop;
    let (idle_style, active_style) = if input.invalid {
        (
            theme.input_invalid_for_viewport_and_blend_space(
                false,
                input.viewport_width,
                input.blend_space,
                backdrop,
            ),
            theme.input_invalid_for_viewport_and_blend_space(
                true,
                input.viewport_width,
                input.blend_space,
                backdrop,
            ),
        )
    } else {
        (
            theme.input_for_viewport_and_blend_space(
                false,
                input.viewport_width,
                input.blend_space,
                backdrop,
            ),
            theme.input_for_viewport_and_blend_space(
                true,
                input.viewport_width,
                input.blend_space,
                backdrop,
            ),
        )
    };
    // #461 / #276: the pinned Input transitions color and box-shadow,
    // excluding border-color. Its focused border switches immediately;
    // only the separately painted halo uses the host's 150 ms fade.
    let base_style = if input.focused {
        active_style
    } else {
        idle_style
    };
    // #359: while focused, a class-declared `focus:` override picks the
    // fill/text-color *role* in place of the theme's own built-in focus
    // look — mirroring how #294's `hover:` override wins over
    // `render_button`'s built-in hover look. `input.resolved.focus_colors()`
    // is `None` unless the class string carried a `focus:` token, so an
    // unstyled field keeps exactly `theme.input(true)`'s look, unchanged.
    let base_style = if let Some((bg_override, fg_override)) = input
        .focused
        .then(|| input.resolved.focus_colors())
        .flatten()
    {
        InputStyle {
            fill: bg_override.map_or(base_style.fill, |role| color_role_fill(role, theme)),
            text_color: fg_override.map_or(base_style.text_color, |role| {
                color_role_foreground(role, theme)
            }),
            ..base_style
        }
    } else {
        base_style
    };
    // A class's own colour wins over the inherited one.
    let base_style = match input
        .inherited
        .filter(|_| input.resolved.foreground.is_none())
    {
        Some(color) => InputStyle {
            text_color: color,
            caret_color: color,
            ..base_style
        },
        None => base_style,
    };
    if input.disabled {
        let dimmed = InputStyle {
            fill: base_style.fill.multiply_alpha(DISABLED_ALPHA_FACTOR),
            stroke: base_style.stroke.multiply_alpha(DISABLED_ALPHA_FACTOR),
            text_color: base_style.text_color.multiply_alpha(DISABLED_ALPHA_FACTOR),
            caret_color: base_style.caret_color.multiply_alpha(DISABLED_ALPHA_FACTOR),
            ..base_style
        };
        (dimmed, base_style)
    } else {
        (base_style, base_style)
    }
}

/// A `TextField`'s placeholder color (#589, promoted from
/// `render_text_field`'s own inline logic for the same reason as
/// [`resolve_text_field_style`]): the theme's `muted_foreground`, dimmed by
/// [`DISABLED_ALPHA_FACTOR`] while disabled.
///
/// Returns `(color, base_color)` (#558 vibrancy review round 8, same
/// reason [`resolve_text_field_style`]'s own return grew a second
/// element): `base_color` is the undimmed `muted_foreground`, equal to
/// `color` whenever `disabled` is `false`.
pub(crate) fn resolve_text_field_placeholder_color(
    theme: &WgpuTheme,
    disabled: bool,
) -> (Color, Color) {
    let base = theme.tokens.muted_foreground;
    if disabled {
        (base.multiply_alpha(DISABLED_ALPHA_FACTOR), base)
    } else {
        (base, base)
    }
}

/// `range` moved onto the char boundaries of `text`, which may have changed
/// since the mark was taken.
pub(crate) fn clamped_range(text: &str, (start, end): (usize, usize)) -> (usize, usize) {
    let floor = |offset: usize| {
        let mut offset = offset.min(text.len());
        while !text.is_char_boundary(offset) {
            offset -= 1;
        }
        offset
    };
    (floor(start), floor(end.max(start)))
}

/// Note where the focused editor's caret shows. Call with the editor's own
/// clips closed and every outer scope still open.
pub(crate) fn record_caret(ctx: &WgpuRenderCtx<'_>, editor: NodeId, caret: Rect) {
    let shown = painted_rect(ctx.scene, caret);
    ctx.registry.editor.borrow_mut().caret = shown.map(|rect| (editor, rect));
}

#[allow(clippy::too_many_arguments)]
fn render_text_field(
    tree: &AppTree,
    node: &mikui_runtime::Node,
    field: &mikui_runtime::TextFieldProps,
    preedit: Option<&PreeditPaint<'_>>,
    edges: button_group::Edges,
    ctx: &mut WgpuRenderCtx<'_>,
    rect: Rect,
    layouts: &mut Vec<NodeLayout>,
) {
    let theme = ctx.theme;
    let focused = !field.disabled && tree.focused_text_field() == Some(node.id);
    let reduced_motion = mikui_runtime::reduced_motion();
    let focus_ring_fade_delta = if reduced_motion {
        1.0
    } else {
        ctx.focus_ring_fade_delta
    };
    let (style, base_style) = resolve_text_field_style(
        theme,
        TextFieldStyleInput {
            resolved: &node.resolved,
            invalid: field.invalid,
            disabled: field.disabled,
            focused,
            viewport_width: ctx.viewport_width,
            blend_space: ctx.blend_space,
            backdrop: ctx.current_background,
            // A grouped editor has the group's colours.
            inherited: (in_invalid_field(tree, node.id)
                && mikui_core::components::input_group::slot_parent(tree, node).is_none())
            .then_some(theme.tokens.destructive),
        },
    );

    // #558 vibrancy review round 8: same overlap-compounding/backdrop-
    // double-counting reasoning as `render_button`'s own `use_layer` —
    // `text_field_editable` paints fill, stroke, value text, and caret as
    // independent overlapping primitives, so disabling the field by
    // pre-dimming each one lets them compound against the real
    // framebuffer instead of applying the group's opacity once. Gated
    // the same way, including `ctx.current_background.a < 1.0`: unlike
    // `Button`, this field's own `multiply_alpha`-based dimming has
    // *never* been backdrop-aware (it predates #506's `disabled_dim`
    // entirely), so the overlap bug here isn't new or vibrancy-specific —
    // but fixing it unconditionally would change every disabled
    // `TextField`'s already-shipped look on an ordinary opaque window,
    // well beyond this PR's own vibrancy scope. Left as a real, narrower
    // pre-existing bug, deliberately not fixed outside the vibrancy case
    // this PR actually touches (see the PR description's own "Review
    // round 8" section for this decision).
    let use_layer =
        field.disabled && ctx.supports_disabled_layers && ctx.current_background.a < 1.0;
    if use_layer {
        ctx.scene
            .push_layer_with_opacity(rect, DISABLED_ALPHA_FACTOR);
    }
    let paint_style =
        input_group::editor_style(tree, node, if use_layer { base_style } else { style });

    let committed;
    let (state, show_caret) = if let Some(preedit) = preedit.filter(|_| focused) {
        // Composition visibility says whether the IME supplies a caret.
        (preedit.state, preedit.show_caret)
    } else {
        committed =
            crate::text_edit::TextEditState::from_parts(&field.value, field.caret, field.anchor);
        // Committed text keeps its caret steady under reduced motion.
        (&committed, focused && (reduced_motion || ctx.caret_visible))
    };
    // The canvas's mark is over the tree's own text; a preedit carries its own.
    let mark = ctx
        .registry
        .editor
        .borrow()
        .composing
        .filter(|mark| focused && mark.node == node.id);
    let (mut composing, mut clause) = match mark {
        Some(mark) => (
            Some(clamped_range(state.text(), mark.range)),
            mark.selection
                .map(|range| clamped_range(state.text(), range)),
        ),
        None => (state.composing(), state.composing_selection()),
    };
    let masked;
    let state = if field.kind == mikui_runtime::TextFieldKind::Password {
        let text = state.text();
        let mask_offset = |byte: usize| text[..byte].chars().count() * '•'.len_utf8();
        let mask = |(start, end)| (mask_offset(start), mask_offset(end));
        composing = composing.map(mask);
        clause = clause.map(mask);
        masked = crate::text_edit::TextEditState::from_parts(
            "•".repeat(text.chars().count()),
            mask_offset(state.caret()),
            state.anchor().map(mask_offset),
        );
        &masked
    } else {
        state
    };
    // A grouped editor squeezed narrow keeps its text inside its own box;
    // otherwise the placeholder runs over the add-ons beside it.
    let grouped = mikui_core::components::input_group::slot_parent(tree, node).is_some();
    if grouped {
        ctx.scene.push_clip(rect);
    }
    let radii = edges.radii(paint_style.corner_radius);
    let (text_rect, caret) = crate::components::text_field_with_edges(
        ctx.scene,
        rect,
        state,
        paint_style,
        ctx.text_system,
        ctx.slug_font_id.unwrap_or(FontId::BITMAP),
        show_caret,
        (edges.chrome(rect, paint_style.stroke_width), radii),
        composing,
        clause,
    );
    if focused {
        record_caret(ctx, node.id, caret.intersect(rect));
    }

    // #480: a focused field additively halos its own edge, the same shape
    // `render_button` already draws via `emit_focus_ring` — matching
    // shadcn's `focus-visible:border-ring focus-visible:ring-ring/50`
    // convention (the *field's own* border-color switch, above in
    // `style.stroke`, plus a separate outer ring — not a single flat
    // border-color swap with no additive ring at all). An invalid field
    // tints the ring `destructive` at `tokens.input_invalid_focus_ring_alpha`
    // instead (shadcn's `aria-invalid:ring-destructive/20`/`dark:…/40`,
    // #394's own DOM analogue in `crates/web/styles.css`), not the
    // ordinary `--ring` color, so a focused invalid field never paints the
    // ordinary ring on top of its destructive border. `multiply_alpha` (not
    // `with_alpha`, #489 review) scales the token's own alpha rather than
    // replacing it outright — `destructive`'s default `0.92` would
    // otherwise be silently discarded, the same convention `render_button`
    // already uses for its own ring via `FOCUS_RING_HALO_ALPHA`. Further
    // scaled by `focus_ring_fade_delta` so the halo fades in (#457).
    // The border switches immediately, matching the pinned Input (#461).
    if focused && mikui_core::components::input_group::slot_parent(tree, node).is_none() {
        input_group::editor_ring(ctx, rect, radii, field.invalid, focus_ring_fade_delta);
    }

    // The placeholder is never part of `TextEditState` (#185's logical
    // model has no notion of one) — painted separately, only while the
    // field is empty, so `text_field_editable`'s own signature/tests stay
    // untouched by this promotion.
    if state.text().is_empty() && !field.placeholder.is_empty() && text_rect.size.width >= 1.0 {
        let (muted, base_muted) = resolve_text_field_placeholder_color(theme, field.disabled);
        let placeholder_style = TextStyle {
            align: TextAlign::Start,
            color: if use_layer { base_muted } else { muted },
            ..style.text_style
        };
        ctx.scene.text(Text {
            rect: text_rect,
            content: field.placeholder.clone(),
            style: placeholder_style,
        });
    }
    if grouped {
        ctx.scene.pop_clip();
    }
    if use_layer {
        ctx.scene.pop_layer();
    }

    ctx.hits.push(HitTestEntry {
        rect,
        node: node.id,
        // Never an action — a text field is focused by a click, not
        // fired; `mikui-graphics`'s `app.rs` decides focus-vs-nothing itself by
        // inspecting `click.node`'s `NodeKind`, the same `ClickHit` a
        // disabled/action-less `Button` hit already produces.
        action: None,
        disabled: field.disabled,
        corner_radii: radii,
        clip_rect: None,
        rounded_clip: None,
        value_rect: None,
        transform: None,
    });

    layouts.push(NodeLayout {
        node: node.id,
        rect,
    });
}

/// Renders [`mikui_runtime::NodeKind::Image`] (#196): maps the tree's
/// source/format tags onto this crate's own [`ImageSource`]/[`ImageEncoding`]
/// (the same "renderer keeps its own copy, this function is the boundary"
/// shape [`map_button_variant`] already establishes for `ButtonVariant`) and
/// delegates to [`crate::components::image`] for the fit/clip math and
/// primitive push. Not interactive — no [`HitTestEntry`], unlike
/// `render_button`.
fn render_image(
    node: &mikui_runtime::Node,
    img: &mikui_runtime::ImageProps,
    ctx: &mut WgpuRenderCtx<'_>,
    rect: Rect,
    layouts: &mut Vec<NodeLayout>,
) {
    let source = match &img.source {
        RuntimeImageSource::Texture(handle) => ImageSource::Host(handle.0),
        RuntimeImageSource::Encoded { format, bytes } => ImageSource::Encoded {
            encoding: match format {
                ImageFormat::Png => ImageEncoding::Png,
                ImageFormat::WebP => ImageEncoding::WebP,
                // ImageFormat is `#[non_exhaustive]`; #196 is the only
                // producer of a tree-stored `Image` node and never yields
                // anything else.
                _ => ImageEncoding::Png,
            },
            bytes: std::sync::Arc::from(bytes.as_slice()),
            cache_key: pack_node_id(node.id),
        },
    };
    let dim = node.class.conversation().is_some()
        && matches!(
            conversation::state(ctx, node),
            Some(
                mikui_runtime::conversation::AttachmentState::Uploading
                    | mikui_runtime::conversation::AttachmentState::Processing
                    | mikui_runtime::conversation::AttachmentState::Error
            )
        );
    if dim {
        ctx.scene.push_layer_with_opacity(rect, 0.6);
    }
    render_image_primitive(
        ctx.scene,
        rect,
        Size::new(img.width as f32, img.height as f32),
        img.fit,
        source,
        ctx.theme.image(),
    );

    if dim {
        ctx.scene.pop_layer();
    }
    layouts.push(NodeLayout {
        node: node.id,
        rect,
    });
}

/// Pack a [`mikui_runtime::NodeId`]'s `(index, generation)` into one `u64` —
/// the texture cache key [`crate::render::Renderer`] keys its
/// decoded-bytes-upload cache on (#196). Stable across frames for a given
/// node (nothing in this issue mutates an already-built `Image` node's
/// source) and distinct from whatever a *different* node — including a
/// slot the arena recycled, which bumps `generation` — would produce.
fn pack_node_id(id: mikui_runtime::NodeId) -> u64 {
    (u64::from(id.index()) << 32) | u64::from(id.generation())
}

/// Sub-pixel (below rendering precision) inset applied to each padding
/// strip's edge that touches `rect`, so the strip stops strictly before
/// `rect`'s own boundary instead of landing exactly on it. Needed because
/// `rect_contains`/`rect_contains_rounded` ([`crate::types`]) are both
/// inclusive on every edge (`>=`/`<=`): without this inset, a query point
/// sitting exactly on the shared line matches *both* `rect`'s hit entry
/// and the (uncornered) strip, and since [`pointer::hit_test`] falls
/// through to the next entry on a miss, `rect`'s correct corner-exclusion
/// rejection at that line doesn't propagate to an overall miss — the
/// strip still claims the point.
const PADDING_STRIP_INSET_PX: f32 = 0.01;

/// Height of an Input Group editor row, the vertical limit for a grouped
/// action's expanded hit target.
const INPUT_GROUP_ROW_HEIGHT_PX: f32 = 36.0;

/// Decompose the ring between `rect` (the painted silhouette) and
/// `hit_rect` (`rect` widened to the touch-target floor) into up to four
/// non-overlapping plain rectangles: a full-width strip above/below `rect`
/// and, flanking only `rect`'s own height, a strip to its left/right. Each
/// strip's edge touching `rect` is inset by [`PADDING_STRIP_INSET_PX`] so
/// it never shares a boundary line with `rect` (see that constant's docs
/// for why). This tiles the widened area without ever covering a pixel of
/// `rect` itself, so pairing it with an unchanged, unexpanded hit entry
/// for `rect` (see `render_button`) exactly reproduces the pre-#186
/// rounded-corner exclusion for every point inside `rect`, while every
/// point strictly outside `rect` but inside `hit_rect` still hits (#186).
/// Returns `None` for a strip with no area once the inset is applied — in
/// particular, every entry is `None` when `hit_rect == rect`.
fn touch_target_padding_strips(rect: Rect, hit_rect: Rect) -> [Option<Rect>; 4] {
    let top = (rect.origin.y - hit_rect.origin.y > PADDING_STRIP_INSET_PX).then(|| {
        Rect::new(
            Point::new(hit_rect.origin.x, hit_rect.origin.y),
            Size::new(
                hit_rect.size.width,
                rect.origin.y - hit_rect.origin.y - PADDING_STRIP_INSET_PX,
            ),
        )
    });
    let bottom = (hit_rect.height_end() - rect.height_end() > PADDING_STRIP_INSET_PX).then(|| {
        Rect::new(
            Point::new(
                hit_rect.origin.x,
                rect.height_end() + PADDING_STRIP_INSET_PX,
            ),
            Size::new(
                hit_rect.size.width,
                hit_rect.height_end() - rect.height_end() - PADDING_STRIP_INSET_PX,
            ),
        )
    });
    let left = (rect.origin.x - hit_rect.origin.x > PADDING_STRIP_INSET_PX).then(|| {
        Rect::new(
            Point::new(hit_rect.origin.x, rect.origin.y),
            Size::new(
                rect.origin.x - hit_rect.origin.x - PADDING_STRIP_INSET_PX,
                rect.size.height,
            ),
        )
    });
    let right = (hit_rect.width_end() - rect.width_end() > PADDING_STRIP_INSET_PX).then(|| {
        Rect::new(
            Point::new(rect.width_end() + PADDING_STRIP_INSET_PX, rect.origin.y),
            Size::new(
                hit_rect.width_end() - rect.width_end() - PADDING_STRIP_INSET_PX,
                rect.size.height,
            ),
        )
    });
    [top, bottom, left, right]
}

/// `pub(crate)` (#577) so `crate::conformance`'s headless theme-color
/// snapshot builder resolves a `Button`'s theme style through the exact
/// same variant mapping `render_button` paints with — one source of truth,
/// not a second copy that could drift from it.
pub(crate) fn map_button_variant(v: ButtonVariant) -> ThemeButtonVariant {
    match v {
        ButtonVariant::Primary => ThemeButtonVariant::Default,
        ButtonVariant::Secondary => ThemeButtonVariant::Secondary,
        ButtonVariant::Destructive => ThemeButtonVariant::Destructive,
        ButtonVariant::Outline => ThemeButtonVariant::Outline,
        ButtonVariant::Ghost => ThemeButtonVariant::Ghost,
        ButtonVariant::Link => ThemeButtonVariant::Link,
        // ButtonVariant is `#[non_exhaustive]` — future variants fall back
        // to the Default style until they get their own arm.
        _ => ThemeButtonVariant::Default,
    }
}

fn card_footer(node: &mikui_runtime::Node) -> bool {
    node.class.raw().starts_with("card-footer ")
}

/// Resolve a `bg-*` [`ColorRole`] to the fill the themed background quad
/// paints. `mikui-web` gets this mapping for free from CSS variables
/// (`var(--card)`); the wgpu walker has to do it explicitly (issue #205).
fn color_role_fill(role: ColorRole, theme: &WgpuTheme) -> Color {
    match role {
        ColorRole::Card => theme.tokens.card_fill,
        ColorRole::Muted => theme.tokens.muted,
        ColorRole::MutedHalf => theme.tokens.muted.with_alpha(0.5),
        ColorRole::Transparent => theme.tokens.surface.with_alpha(0.0),
        // #352: `hover:bg-accent` (showcase-common's Ghost/Link button
        // feedback) — reuse the Ghost variant's own hover fill rather than
        // a new dedicated token, since that's exactly what shadcn's
        // `--accent` is: the hover background for chromeless buttons.
        ColorRole::Accent => theme.tokens.button_ghost_active_fill,
        // `ColorRole` is `#[non_exhaustive]` and today only `bg-card` /
        // `bg-accent` ever set `ResolvedStyle::background` — the other
        // roles are text-only. Fall back to the neutral surface token
        // rather than panic.
        _ => theme.tokens.surface,
    }
}

/// Resolve a `text-*` [`ColorRole`] to a concrete text color.
fn color_role_foreground(role: ColorRole, theme: &WgpuTheme) -> Color {
    match role {
        ColorRole::Card => theme.tokens.card_fill,
        ColorRole::CardForeground => theme.tokens.surface_foreground,
        ColorRole::Foreground => theme.tokens.surface_foreground,
        ColorRole::MutedForeground => theme.tokens.muted_foreground,
        ColorRole::Destructive => theme.tokens.destructive,
        ColorRole::Success => theme.tokens.success,
        ColorRole::Warning => theme.tokens.warning,
        // #352: `hover:text-accent-foreground` pairs with `Accent`'s fill —
        // same surface-foreground tone as the other foreground roles above.
        ColorRole::AccentForeground => theme.tokens.surface_foreground,
        _ => theme.tokens.surface_foreground,
    }
}

/// #434: `font-semibold`/`font-bold` (`ResolvedStyle::font_semibold`/
/// `font_bold`, `mikui_runtime::style`) both map to [`FontWeight::Bold`] —
/// the renderer has exactly one non-regular bold face registered (see
/// `slug_text::expand_text_primitive`), so there is no distinct "semibold"
/// slot to route to separately. #440: `font-medium`
/// (`ResolvedStyle::font_medium`) now routes to [`FontWeight::Medium`],
/// which `measure_text_inner`/`expand_text_primitive` already resolve to
/// the registered `slug_font_id_medium` face.
fn resolved_font_weight(style: &ResolvedStyle) -> FontWeight {
    if style.font_semibold || style.font_bold {
        FontWeight::Bold
    } else if style.font_medium {
        FontWeight::Medium
    } else {
        FontWeight::Regular
    }
}

/// The line that goes with a font size when nothing else asks for one.
fn paired_line_height_px(font_size_px: f32) -> f32 {
    match font_size_px {
        12.0 => 16.0,
        14.0 => 20.0,
        16.0 => 24.0,
        18.0 | 20.0 => 28.0,
        24.0 => 32.0,
        30.0 => 36.0,
        36.0 => 40.0,
        size => (size * 1.25).max(size + 2.0),
    }
}

/// `(top_inset, bottom_inset)` a `Text` leaf's own `border`/`border-t`/
/// `border-b` adds to its box's *total* height (#505 review follow-up):
/// real CSS always grows an auto-height box by its border thickness (the
/// border sits outside the padding, not inside the content area), so a
/// bordered row is taller than an otherwise-identical unbordered one —
/// `examples/shadcn-parity`'s own 10-row `ScrollArea` fixture is exactly
/// this case (9 `border-b` rows + 1 last row with none). `style.border`
/// (all sides) counts as both edges, mirroring `render_text_borders`'s own
/// "`border` wins outright over the two directional flags" precedence.
fn text_border_insets_px(style: &ResolvedStyle, hairline_px: f32) -> (f32, f32) {
    if style.border {
        return (hairline_px, hairline_px);
    }
    let top = if style.border_top { hairline_px } else { 0.0 };
    let bottom = if style.border_bottom {
        hairline_px
    } else {
        0.0
    };
    (top, bottom)
}

/// `pub(crate)` (#577) so `crate::conformance`'s headless snapshot builder
/// resolves a `Text` node's font size through the exact same pure function
/// `render_text`/`WgpuLeafMeasure::measure_text_inner` do — one source of
/// truth, not a second copy that could drift from it.
pub(crate) fn text_font_size_px(variant: TextVariant, style: &ResolvedStyle) -> f32 {
    if style.text_rem_08 {
        return 12.8;
    }
    // Explicit class-driven size wins over the variant default.
    if let Some(size) = style.text_size {
        return match size {
            mikui_runtime::style::TextSize::Xs => 12.0,
            mikui_runtime::style::TextSize::Sm => 14.0,
            mikui_runtime::style::TextSize::Lg => 18.0,
            mikui_runtime::style::TextSize::Xl3 => 30.0,
            mikui_runtime::style::TextSize::Xl => 20.0,
            mikui_runtime::style::TextSize::Xl2 => 24.0,
            mikui_runtime::style::TextSize::Xl4 => 36.0,
            // TextSize is `#[non_exhaustive]`; future variants fall back to body.
            _ => 16.0,
        };
    }
    match variant {
        TextVariant::Heading1 => 32.0,
        TextVariant::Heading2 => 24.0,
        TextVariant::Heading3 => 20.0,
        TextVariant::Heading4 => 18.0,
        TextVariant::Body | TextVariant::Code => 16.0,
        TextVariant::Caption | TextVariant::Label => 14.0,
        _ => 16.0,
    }
}

/// The line height of a text, shared by measurement and paint: the element's
/// paragraph rhythm, else its `leading-*` class, else the font size's pair.
/// Rounded to 1/64 px so that whole lines add up exactly, and at least the
/// 1 px that paint advances by.
pub(crate) fn resolved_line_height_px(
    font_size: f32,
    style: &ResolvedStyle,
    paragraph: Option<&Paragraph>,
) -> f32 {
    let factor = paragraph
        .map(|paragraph| paragraph.line_height_em)
        .or_else(|| style.leading_variant().map(|leading| leading.factor()))
        .or_else(|| {
            // The ratio of the size around it, as CSS inherits a ratio.
            style.text_rem_08.then(|| {
                let around = ResolvedStyle {
                    text_rem_08: false,
                    ..style.clone()
                };
                let size = text_font_size_px(TextVariant::Body, &around);
                paired_line_height_px(size) / size
            })
        });
    let line = factor.map_or_else(
        || paired_line_height_px(font_size),
        |factor| font_size * factor,
    );
    ((line * 64.0).round() / 64.0).max(1.0)
}

// allow: forward-compat scaffold — the runtime→theme `TextVariant` mapping is
// not yet wired into the text render path (unlike its sibling
// `map_button_variant`, which has a live consumer). Kept here so the mapping
// lives beside `text_font_size_px` for when the theme text path lands.
#[allow(dead_code)]
fn map_text_variant(v: TextVariant) -> ThemeTextVariant {
    match v {
        variant if variant.heading_level().is_some() => ThemeTextVariant::Heading,
        TextVariant::Caption | TextVariant::Label => ThemeTextVariant::Muted,
        TextVariant::Body | TextVariant::Code => ThemeTextVariant::Body,
        _ => ThemeTextVariant::Body,
    }
}

#[cfg(test)]
pub(crate) use tests::walk as test_walk;

#[cfg(all(test, feature = "slug", feature = "gpu-tests"))]
pub(crate) use icon::tests::status_circle_scene;

#[cfg(test)]
mod tests {
    use super::*;
    use crate::bridge::WgpuRendererRegistry;
    use crate::components::DISABLED_CSS_ALPHA_FACTOR;
    use crate::pointer;
    use crate::types::Insets;
    use crate::types::{NodeTransform, Primitive, Size, Text as PrimitiveText};
    use mikui_core::components::{
        Button, Card, Mikui as CoreMikui, ScrollArea, Text as CoreText, View,
    };
    use mikui_text::BitmapTextSystem;

    /// Mirrors `WgpuTheme::default().tokens.spacing.button_height` (#287
    /// promoted this from a `walker.rs`-local production constant into a
    /// real theme token — see `WgpuLeafMeasure::measure_button`). Kept here
    /// as a plain literal so these pre-existing assertions don't need a
    /// `WgpuTheme::default()` constructed at every call site.
    const BUTTON_HEIGHT_PX: f32 = 36.0;

    /// The trigger of the only Select, in a tree set up as this crate's hosts
    /// set theirs up: they draw its options from its props.
    fn the_select(core: &mut mikui_core::components::Mikui) -> mikui_runtime::NodeId {
        core.tree()
            .nodes()
            .find(|node| matches!(&node.kind, mikui_runtime::NodeKind::Custom { type_name, .. } if type_name == "select"))
            .expect("a select")
            .id
    }

    pub(crate) fn walk(core: &CoreMikui) -> WalkOutput {
        walk_with_viewport(core, Size::new(800.0, 600.0))
    }

    /// [`walk`], but against a caller-chosen viewport (#437) instead of the
    /// fixed 800×600 every other test uses — for tests that specifically
    /// exercise viewport-width-dependent resolution (`WgpuTheme::
    /// input_for_viewport`).
    fn walk_with_viewport(core: &CoreMikui, viewport: Size) -> WalkOutput {
        let registry = WgpuRendererRegistry::with_defaults();
        let text_system = BitmapTextSystem::new();
        let options = WalkOptions {
            viewport,
            theme: WgpuTheme::default(),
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
        walk_app_tree(core.tree(), &registry, &options).expect("walk")
    }

    #[test]
    fn standalone_label_hit_uses_the_first_control_and_its_disabled_state() {
        use mikui_core::components::{Checkbox, Label};

        for disabled in [false, true] {
            let core = CoreMikui::new()
                .child(Checkbox::new().id("terms").disabled(disabled))
                .child(Label::new("Accept terms").for_id("terms"))
                .child(Checkbox::new().id("terms"));
            let tree = core.tree();
            let children = &tree.get(tree.root()).unwrap().children;
            let output = walk(&core);
            let rect = output
                .layouts
                .iter()
                .find(|entry| entry.node == children[1])
                .unwrap()
                .rect;
            let hit = output
                .hit_tests
                .iter()
                .find(|hit| hit.rect == rect)
                .unwrap();
            assert_eq!(hit.node, children[0]);
            assert_eq!(hit.disabled, disabled);
        }
    }

    #[test]
    fn interactive_view_focus_ring_is_independent_of_selection() {
        use mikui_core::components::RadioCards;

        let core = CoreMikui::new().child(
            RadioCards::new("Delivery")
                .option("Standard", "Two days")
                .option("Express", "Tomorrow"),
        );
        let tree = core.tree();
        let radio = tree.get(tree.root()).unwrap().children[0];
        let first = tree.get(radio).unwrap().children[0];
        let registry = WgpuRendererRegistry::with_defaults();
        let text_system = BitmapTextSystem::new();
        let walk = |focused_node| {
            walk_app_tree(
                tree,
                &registry,
                &WalkOptions {
                    viewport: Size::new(480.0, 340.0),
                    theme: WgpuTheme::default(),
                    text_system: &text_system,
                    slug_font_id: None,
                    slug_font_id_bold: None,
                    slug_font_id_medium: None,
                    caret_visible: true,
                    focus_ring_fade_delta: 1.0,
                    scroll_offsets: &HashMap::new(),
                    hovered_node: None,
                    armed_node: None,
                    focused_node,
                    root_backdrop: None,
                    blend_space: BlendSpace::Linear,
                },
            )
            .unwrap()
        };
        let blurred = walk(None);
        let focused = walk(Some(first));
        let rect = focused
            .layouts
            .iter()
            .find(|frame| frame.node == first)
            .unwrap()
            .rect;
        let ring_count = |out: &WalkOutput| {
            out.scene.primitives.iter().filter(|primitive| {
            matches!(primitive, Primitive::Quad(quad) if quad.rect == rect.expand(-2.0)
                && quad.fill == Color::TRANSPARENT
                && quad.stroke.is_some_and(|stroke| stroke.color == WgpuTheme::default().tokens.primary_ring))
        }).count()
        };
        assert_eq!(ring_count(&blurred), 0);
        assert_eq!(ring_count(&focused), 1);
    }

    #[test]
    fn element_geometry_full_width_button_paints_and_hits_the_expanded_box() {
        use mikui_runtime::view_geometry::ViewGeometry;

        let mut core = CoreMikui::new().child(
            View::new().class("w-48 p-4 flex flex-col").child(
                Button::new("Apply")
                    .variant(ButtonVariant::Outline)
                    .size(mikui_core::components::ButtonSize::Sm)
                    .rounded(true)
                    .on_press(|| {}),
            ),
        );
        let tree = core.tree_mut();
        let column = tree.get(tree.root()).unwrap().children[0];
        let button = tree.get(column).unwrap().children[0];
        tree.set_presentation(
            button,
            ViewGeometry {
                full_width: true,
                ..ViewGeometry::default()
            },
        );
        let out = walk(&core);
        let rect = out
            .layouts
            .iter()
            .find(|frame| frame.node == button)
            .unwrap()
            .rect;
        assert_eq!(rect.origin.x, 16.0);
        assert_eq!(rect.size.width, 160.0);
        assert!(out.scene.primitives.iter().any(|primitive| {
            matches!(primitive, Primitive::Quad(quad) if quad.rect == rect
                && quad.corner_radii.top_left == rect.size.height / 2.0)
        }));
        let far_edge = Point::new(rect.width_end() - 3.0, rect.center().y);
        assert_eq!(
            pointer::hit_test(&out.hit_tests, far_edge).unwrap().node,
            button
        );
    }

    #[test]
    fn line_clamp_limits_wrapped_height_without_changing_content_or_short_text() {
        use mikui_style::element::LineClamp;
        let long = "A very long sentence that takes several lines to wrap. ".repeat(20);
        let mut core = CoreMikui::new().child(
            View::new()
                .class("w-48 flex flex-col")
                .child(CoreText::new("One line"))
                .child(CoreText::new(&long)),
        );
        let root = core.tree().get(core.tree().root()).unwrap().children[0];
        let [first, second] = core.tree().get(root).unwrap().children[..] else {
            panic!()
        };
        let original = walk_with_scroll_offsets(&core, &HashMap::new());
        let clamp = LineClamp(std::num::NonZeroU16::new(2).unwrap());
        for id in [first, second] {
            core.tree_mut().set_presentation(id, clamp);
        }
        let output = walk_with_scroll_offsets(&core, &HashMap::new());
        let height = |out: &WalkOutput, id| {
            out.layouts
                .iter()
                .find(|e| e.node == id)
                .unwrap()
                .rect
                .size
                .height
        };
        let line = height(&original, first);
        assert!(height(&original, second) > 2. * line);
        assert_eq!(height(&output, first), line);
        assert_eq!(height(&output, second), 2. * line);
        assert!(output.scene.primitives.iter().any(|p| matches!(p, Primitive::Text(t) if t.content == long && t.rect.size.height == 2. * line)));
    }

    #[test]
    fn element_geometry_frameless_scroll_area_keeps_its_viewport_and_hits() {
        use mikui_runtime::view_geometry::Frameless;

        let mut core = CoreMikui::new().child(
            ScrollArea::new()
                .class("w-48 h-16 flex flex-col gap-4")
                .child(Button::new("First").on_press(|| {}))
                .child(Button::new("Second").on_press(|| {}))
                .child(Button::new("Third").on_press(|| {})),
        );
        let tree = core.tree();
        let area = tree.get(tree.root()).unwrap().children[0];
        let first = tree.get(area).unwrap().children[0];
        let third = tree.get(area).unwrap().children[2];
        let offsets = HashMap::from([(area, 12.0)]);
        let framed = walk_with_scroll_offsets(&core, &offsets);
        core.tree_mut().set_presentation(area, Frameless);
        let frameless = walk_with_scroll_offsets(&core, &offsets);

        let viewport = framed.scroll_viewports[&area];
        let clip_start = |out: &WalkOutput| {
            out.scene.primitives.iter().position(|primitive| {
                matches!(primitive, Primitive::PushClipRounded(rect, _) if *rect == viewport.rect)
            }).unwrap()
        };
        assert!(clip_start(&framed) > 0);
        assert_eq!(clip_start(&frameless), 0);
        assert_eq!(frameless.scroll_viewports[&area], viewport);
        assert_eq!(frameless.scroll_offsets[&area], 12.0);
        assert_eq!(
            frameless.scroll_content_lens[&area],
            framed.scroll_content_lens[&area]
        );
        assert_eq!(
            frameless
                .hit_tests
                .iter()
                .find(|hit| hit.node == first)
                .unwrap()
                .clip_rect,
            Some(viewport.rect)
        );
        assert!(frameless.hit_tests.iter().all(|hit| hit.node != third));
    }

    /// Open each overlay of `core` in tree order, on a page scrolled inside a
    /// canvas taller than its visible part, and return the scrims of each
    /// state: closed first, then after each opening.
    fn scrims_while_opening(core: CoreMikui, visible: Rect) -> Vec<Vec<crate::types::Scrim>> {
        use mikui_core::components::{alert_dialog, overlay};

        let mut core = core;
        let tree = core.tree_mut();
        let registry = WgpuRendererRegistry::with_defaults();
        let text_system = BitmapTextSystem::new();
        let scroll_offsets = HashMap::new();
        let options = WalkOptions {
            viewport: Size::new(500.0, 1200.0),
            theme: WgpuTheme::default(),
            text_system: &text_system,
            slug_font_id: None,
            slug_font_id_bold: None,
            slug_font_id_medium: None,
            caret_visible: true,
            focus_ring_fade_delta: 1.0,
            scroll_offsets: &scroll_offsets,
            hovered_node: None,
            armed_node: None,
            focused_node: None,
            root_backdrop: None,
            blend_space: BlendSpace::Linear,
        };
        let bounds = overlay::Bounds {
            x: visible.origin.x,
            y: visible.origin.y,
            width: visible.size.width,
            height: visible.size.height,
        };
        let scrims = |tree: &mut AppTree| {
            let (out, _) =
                walk_app_tree_windowed_in_viewport(tree, &registry, &options, visible).unwrap();
            out.scene
                .primitives
                .iter()
                .filter_map(|primitive| match primitive {
                    Primitive::Scrim(scrim) => Some(*scrim),
                    _ => None,
                })
                .collect::<Vec<_>>()
        };
        let mut states = vec![scrims(tree)];
        let mut ids: Vec<NodeId> = tree.nodes().map(|node| node.id).collect();
        ids.sort_by_key(|id| {
            let mut depth = 0;
            let mut at = *id;
            while let Some(parent) = tree.get(at).and_then(|node| node.parent) {
                depth += 1;
                at = parent;
            }
            depth
        });
        for id in ids {
            let opened = if let Some((trigger, _)) = overlay::parts(tree, id) {
                overlay::activate(tree, trigger, bounds).is_some()
            } else {
                alert_dialog::open_alert_dialog(tree, id)
            };
            if opened {
                states.push(scrims(tree));
            }
        }
        states
    }

    #[test]
    fn modal_overlays_emit_one_shared_scrim_each_over_the_viewport() {
        use mikui_core::components::{
            alert_dialog::AlertDialogSize, AlertDialog, Dialog, Drawer, Questionnaire,
            QuestionnaireLayout,
        };
        use mikui_core::headless::questionnaire::{Choice, Item};
        use mikui_style::element::Scrim;

        let visible = Rect::new(Point::new(0.0, 300.0), Size::new(500.0, 500.0));
        let tall = || View::new().class("h-128");
        let page = |overlay: CoreMikui| overlay.child(tall()).child(tall());
        let cases: [(&str, CoreMikui, Scrim); 4] = [
            (
                "alert dialog",
                page(
                    CoreMikui::new()
                        .child(AlertDialog::new("Delete").size(AlertDialogSize::Default)),
                ),
                Scrim::MODAL,
            ),
            (
                "dialog",
                page(CoreMikui::new().child(Dialog::new("Open", "Title"))),
                Scrim::MODAL,
            ),
            (
                "drawer",
                page(CoreMikui::new().child(Drawer::new(Button::new("Open"), "Title"))),
                Scrim::FLOATING_PANEL,
            ),
            (
                "questionnaire dialog",
                page(
                    CoreMikui::new().child(
                        Questionnaire::new(vec![Item::new("detail").choice(Choice::new("brief"))])
                            .layout(QuestionnaireLayout::Dialog),
                    ),
                ),
                Scrim::MODAL,
            ),
        ];
        for (name, core, expected) in cases {
            let states = scrims_while_opening(core, visible);
            assert_eq!(states.len(), 2, "{name}: one overlay opens");
            assert!(states[0].is_empty(), "{name}: nothing while closed");
            let [scrim] = states[1][..] else {
                panic!("{name}: {} scrims", states[1].len());
            };
            assert_eq!(
                scrim.color,
                Color::rgba(0., 0., 0., expected.alpha),
                "{name}"
            );
            assert_eq!(scrim.sigma, expected.blur, "{name}");
            assert_eq!(scrim.rect.intersect(visible), visible, "{name}: covers");
            assert_eq!(
                scrim.fallback,
                crate::theme::css_neutral_fill(
                    scrim.color,
                    seed_ambient_background(&WgpuTheme::default(), None),
                    BlendSpace::Linear,
                ),
                "{name}"
            );
        }
    }

    #[test]
    fn nested_modal_overlays_emit_a_scrim_each() {
        use mikui_core::components::Drawer;

        let core = CoreMikui::new().child(
            Drawer::new(Button::new("Open"), "Outer")
                .child(Drawer::new(Button::new("Open inner"), "Inner")),
        );
        let visible = Rect::new(Point::new(0.0, 0.0), Size::new(500.0, 800.0));
        let states = scrims_while_opening(core, visible);
        assert_eq!(states.iter().map(Vec::len).collect::<Vec<_>>(), [0, 1, 2]);
    }

    #[test]
    fn fixed_layers_preserve_viewport_origin_and_only_modal_layers_drop_underlying_hits() {
        use mikui_core::components::{overlay, Drawer};

        for modal in [false, true] {
            let mut core = CoreMikui::new().child(
                ScrollArea::new()
                    .class("h-32")
                    .child(Button::new("Outside").on_press(|| {}))
                    .child(
                        Drawer::new(Button::new("Open"), "Title")
                            .modal(modal)
                            .child(View::new().class("h-128"))
                            .close(Button::new("Close")),
                    )
                    .child(View::new().class("h-48")),
            );
            let tree = core.tree_mut();
            let outer = tree.get(tree.root()).unwrap().children[0];
            let children = &tree.get(outer).unwrap().children;
            let (outside, root, tail) = (children[0], children[1], children[2]);
            let (trigger, panel) = overlay::parts(tree, root).unwrap();
            let body = tree
                .get(panel)
                .unwrap()
                .children
                .iter()
                .copied()
                .find(|&id| matches!(tree.get(id).unwrap().kind, NodeKind::ScrollArea(_)))
                .unwrap();
            let registry = WgpuRendererRegistry::with_defaults();
            let text_system = BitmapTextSystem::new();
            let scroll_offsets = HashMap::from([(outer, 12.0), (body, 20.0)]);
            let options = WalkOptions {
                viewport: Size::new(500.0, 900.0),
                theme: WgpuTheme::default(),
                text_system: &text_system,
                slug_font_id: None,
                slug_font_id_bold: None,
                slug_font_id_medium: None,
                caret_visible: true,
                focus_ring_fade_delta: 1.0,
                scroll_offsets: &scroll_offsets,
                hovered_node: None,
                armed_node: None,
                focused_node: None,
                root_backdrop: None,
                blend_space: BlendSpace::Linear,
            };
            let visible = Rect::new(Point::new(13.0, 100.0), Size::new(460.0, 470.0));
            let bounds = overlay::Bounds {
                x: 13.0,
                y: 100.0,
                width: 460.0,
                height: 470.0,
            };
            let (closed, _) =
                walk_app_tree_windowed_in_viewport(tree, &registry, &options, visible).unwrap();
            let close = overlay::activate(tree, trigger, bounds).unwrap();
            let layer = overlay::layers(tree, bounds)[0];
            let (open, _) =
                walk_app_tree_windowed_in_viewport(tree, &registry, &options, visible).unwrap();
            let frame = |out: &WalkOutput, id| {
                out.layouts
                    .iter()
                    .find(|frame| frame.node == id)
                    .unwrap()
                    .rect
            };
            let rect = frame(&open, panel);
            assert_eq!(rect.origin, Point::new(layer.rect.x, layer.rect.y));
            assert_eq!(
                rect.height_end(),
                visible.height_end() - mikui_style::drawer::drawer().geometry.inset
            );
            assert_eq!(frame(&closed, tail), frame(&open, tail));
            assert_eq!(
                open.scroll_content_lens[&outer],
                closed.scroll_content_lens[&outer]
            );
            assert_eq!(open.scroll_offsets[&body], 20.0);
            assert_eq!(
                open.layouts
                    .iter()
                    .filter(|frame| frame.node == panel)
                    .count(),
                1
            );
            let close_hit = open.hit_tests.iter().find(|hit| hit.node == close).unwrap();
            assert!(close_hit.rect.height_end() <= rect.height_end());
            assert_eq!(close_hit.clip_rect, Some(rect));
            assert!(close_hit.rounded_clip.is_some());
            assert_eq!(open.hit_tests.iter().any(|hit| hit.node == outside), !modal);
            assert_eq!(open.scene.primitives.iter().filter(|primitive| {
                matches!(primitive, Primitive::Scrim(scrim) if scrim.rect == visible && scrim.color.a == layer.scrim.alpha)
            }).count(), usize::from(modal));
        }
    }

    #[test]
    fn spinner_paints_a_static_arc_without_an_app_clock() {
        use mikui_core::components::Spinner;

        let core = CoreMikui::new().child(Spinner::new());
        let tree = core.tree();
        let id = tree.get(tree.root()).unwrap().children[0];
        let out = walk(&core);
        let rect = out.layouts.iter().find(|l| l.node == id).unwrap().rect;
        assert_eq!(rect.size, Size::new(Spinner::SIZE, Spinner::SIZE));
        assert!(out.hit_tests.is_empty());
        assert!(out.scene.primitives.windows(2).any(|pair| {
            let Primitive::PushTransform(t) = &pair[0] else {
                return false;
            };
            #[cfg(feature = "slug")]
            let arc = matches!(pair[1], Primitive::VectorPath(_));
            #[cfg(not(feature = "slug"))]
            let arc = matches!(pair[1], Primitive::Quad(_));
            t.pivot == rect.center() && t.rotation == 0.0 && arc
        }));
    }

    #[cfg(not(native_shell))]
    #[test]
    fn menubar_without_winit_has_no_builtin_focus_stop_or_trigger_strip() {
        use mikui_core::components::{Menubar, MenubarMenu};

        let core = CoreMikui::new()
            .child(Menubar::new("Commands").menu(MenubarMenu::new("File").item("Open")));
        let tree = core.tree();
        let id = tree.get(tree.root()).unwrap().children[0];
        assert!(!is_keyboard_focusable(tree.get(id).unwrap()));
        let out = walk(&core);
        assert!(out.hit_tests.is_empty());
        let bar = out.layouts.iter().find(|layout| layout.node == id).unwrap();
        assert_eq!(bar.rect.size.height, 0.0);
    }

    #[test]
    fn inline_file_title_opens_the_card_and_the_secondary_action_wins_on_its_own_bounds() {
        use mikui_core::components::{Attachment, Button, Message};
        use mikui_runtime::conversation::ConversationSlot as Slot;
        let core = CoreMikui::new().child(
            Message::new().inline().child(
                Attachment::file("report.pdf")
                    .on_open(|| {})
                    .action(Button::new("Save").on_press(|| {})),
            ),
        );
        let frame = walk_with_viewport(&core, Size::new(320., 160.));
        let slot = |id| core.tree().get(id).unwrap().class.conversation();
        for (target, expected) in [
            (Slot::AttachmentTitle, Slot::AttachmentTrigger),
            (Slot::AttachmentAction, Slot::AttachmentAction),
        ] {
            let at = frame
                .layouts
                .iter()
                .find(|layout| slot(layout.node) == Some(target))
                .unwrap()
                .rect
                .center();
            let hit = pointer::hit_test(&frame.hit_tests, at).unwrap();
            assert_eq!(slot(hit.node), Some(expected));
        }
    }

    #[test]
    fn attachment_group_scrolls_and_clips_hits_in_both_directions() {
        use mikui_core::components::{Attachment, AttachmentGroup, View};
        use mikui_runtime::conversation::ConversationSlot as Slot;

        for direction in [mikui_runtime::Direction::Ltr, mikui_runtime::Direction::Rtl] {
            let group = AttachmentGroup::new()
                .class("w-40")
                .child(
                    Attachment::new("First")
                        .class("w-32 shrink-0")
                        .on_open(|| {}),
                )
                .child(
                    Attachment::new("Second")
                        .class("w-32 shrink-0")
                        .on_open(|| {}),
                );
            let core = CoreMikui::new().child(View::new().direction(direction).child(group));
            let tree = core.tree();
            let group_id = tree
                .nodes()
                .find(|node| node.class.conversation() == Some(Slot::AttachmentGroup))
                .unwrap()
                .id;
            let triggers: Vec<_> = tree
                .nodes()
                .filter(|node| node.class.conversation() == Some(Slot::AttachmentTrigger))
                .map(|node| node.id)
                .collect();
            let scene = |offsets| {
                let text = BitmapTextSystem::new();
                let options = WalkOptions {
                    viewport: Size::new(240.0, 100.0),
                    theme: WgpuTheme::default(),
                    text_system: &text,
                    slug_font_id: None,
                    slug_font_id_bold: None,
                    slug_font_id_medium: None,
                    caret_visible: true,
                    focus_ring_fade_delta: 1.0,
                    scroll_offsets: offsets,
                    hovered_node: None,
                    armed_node: None,
                    focused_node: None,
                    root_backdrop: None,
                    blend_space: BlendSpace::Linear,
                };
                walk_app_tree(tree, &WgpuRendererRegistry::with_defaults(), &options).unwrap()
            };
            let empty_offsets = HashMap::new();
            let before = scene(&empty_offsets);
            let after = scene(&HashMap::from([(group_id, 82.0)]));
            let rect = |frame: &WalkOutput, id| {
                frame
                    .layouts
                    .iter()
                    .find(|layout| layout.node == id)
                    .unwrap()
                    .rect
            };
            let viewport = rect(&after, group_id);
            assert_eq!(viewport, rect(&before, group_id));
            assert!(after.scroll_content_lens[&group_id] > viewport.size.width);
            let shift = rect(&after, triggers[1]).origin.x - rect(&before, triggers[1]).origin.x;
            let inline_sign = if direction == mikui_runtime::Direction::Rtl {
                1.0
            } else {
                -1.0
            };
            assert_eq!(shift, inline_sign * 82.0);
            let before_hit = before
                .hit_tests
                .iter()
                .find(|hit| hit.node == triggers[1])
                .unwrap();
            let after_hit = after
                .hit_tests
                .iter()
                .find(|hit| hit.node == triggers[1])
                .unwrap();
            assert_eq!(before_hit.clip_rect, Some(viewport));
            assert_eq!(after_hit.clip_rect, Some(viewport));
            assert!(
                viewport.intersect(after_hit.rect).size.width
                    > viewport.intersect(before_hit.rect).size.width
            );
        }
    }

    #[test]
    fn conversation_wraps_inside_a_bounded_column_and_keeps_actions_in_flow() {
        use mikui_core::components::{
            Attachment, Bubble, BubbleVariant, Button, Marker, MarkerVariant, Message,
            MessageAlign, MessageGroup, ReactionSide,
        };
        use mikui_core::components::{Icon, IconLabel, IconStatus};
        use mikui_runtime::conversation::ConversationSlot as Slot;
        let file = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2"><path d="M6 3h8l4 4v14H6z"/></svg>"#;
        let long = "東京é".repeat(32);
        let core = CoreMikui::new().child(
            MessageGroup::new()
                .child(
                    Marker::new(&long)
                        .variant(MarkerVariant::Separator)
                        .icon(Icon::status(IconStatus::Neutral, IconLabel::Decorative)),
                )
                .child(
                    Message::new()
                        .align(MessageAlign::End)
                        .avatar("ME")
                        .child(Bubble::new(&long).reactions_at(
                            "ok",
                            ReactionSide::Top,
                            MessageAlign::End,
                        ))
                        .child(Bubble::new("ok").variant(BubbleVariant::Ghost))
                        .child(
                            Attachment::new(&long)
                                .description("2 KB")
                                .icon(Icon::from_document(
                                    mikui_svg::parse_svg(file).unwrap(),
                                    IconLabel::Decorative,
                                ))
                                .on_open(|| {})
                                .action(Button::new("Save").on_press(|| {})),
                        ),
                ),
        );
        for width in [48.0, 144.0, 360.0, 800.0] {
            let frame = walk_with_viewport(&core, Size::new(width, 12000.0));
            let slot = |id| core.tree().get(id).unwrap().class.conversation();
            let rect = |kind| {
                frame
                    .layouts
                    .iter()
                    .find(|l| slot(l.node) == Some(kind))
                    .unwrap()
                    .rect
            };
            for l in &frame.layouts {
                assert!(
                    l.rect.origin.x >= -0.01 && l.rect.origin.x + l.rect.size.width <= width + 0.01,
                    "width {width}, {:?} {:?}",
                    slot(l.node),
                    l.rect
                );
            }
            let avatar = rect(Slot::MessageAvatar);
            assert!(
                (avatar.origin.x + avatar.size.width - width).abs() < 0.01,
                "end avatar at width {width}: {avatar:?}"
            );
            let bubble = rect(Slot::BubbleContent(BubbleVariant::Default));
            let body = rect(Slot::MessageContent(MessageAlign::End));
            let reaction = rect(Slot::BubbleReactions(ReactionSide::Top, MessageAlign::End));
            assert!(bubble.size.width <= body.size.width * 0.8 + 0.01);
            assert!(
                (bubble.origin.x + bubble.size.width - body.origin.x - body.size.width).abs()
                    < 0.01
            );
            assert!(reaction.origin.y + reaction.size.height <= bubble.origin.y);
            assert!(frame.scene.primitives.iter().any(|p| matches!(p, Primitive::Quad(q) if q.rect == bubble && q.fill == WgpuTheme::default().tokens.primary)));
            let open = rect(Slot::AttachmentTrigger);
            let save = rect(Slot::AttachmentAction);
            assert!(crate::types::rect_contains(open, save.center()));
            assert_eq!(
                pointer::hit_test(&frame.hit_tests, save.center())
                    .unwrap()
                    .node,
                core.tree()
                    .nodes()
                    .find(|node| node.class.conversation() == Some(Slot::AttachmentAction))
                    .unwrap()
                    .id,
            );
            assert_eq!(
                frame
                    .hit_tests
                    .iter()
                    .filter_map(|hit| hit.action)
                    .collect::<std::collections::HashSet<_>>()
                    .len(),
                2
            );
        }
    }

    #[test]
    fn issue_275_wgpu_uses_full_extent_and_paints_the_scrolled_window() {
        use std::{cell::Cell, num::NonZeroU32, rc::Rc};

        let built = Rc::new(Cell::new(0));
        let counter = Rc::clone(&built);
        let mut core = CoreMikui::new().child(
            ScrollArea::windowed(10_000, NonZeroU32::new(24).unwrap(), move |index| {
                counter.set(counter.get() + 1);
                CoreText::new(format!("Row {index}"))
            })
            .class("w-80 h-24 p-1"),
        );
        let tree = core.tree_mut();
        let area = tree.get(tree.root()).unwrap().children[0];
        let theme = WgpuTheme::default();
        let text = BitmapTextSystem::new();
        let registry = WgpuRendererRegistry::with_defaults();
        let mut cache = WalkCache::new();
        let mut walk = |tree: &mut AppTree, offset| {
            let offsets = HashMap::from([(area, offset)]);
            let options = WalkOptions {
                viewport: Size::new(320.0, 120.0),
                theme,
                text_system: &text,
                slug_font_id: None,
                slug_font_id_bold: None,
                slug_font_id_medium: None,
                caret_visible: true,
                focus_ring_fade_delta: 1.0,
                scroll_offsets: &offsets,
                hovered_node: None,
                armed_node: None,
                focused_node: None,
                root_backdrop: None,
                blend_space: BlendSpace::Linear,
            };
            walk_app_tree_windowed(tree, &registry, &options, Some(&mut cache))
                .unwrap()
                .0
        };

        let top = walk(tree, 0.0);
        let first = built.get();
        let bottom = walk(tree, f32::MAX);
        let mounted = tree.mounted_windowed_rows(area);
        assert!(first <= 7 && mounted.len() <= 7);
        assert_eq!(built.get(), first + mounted.len());
        assert_eq!(top.scroll_content_lens[&area], 240_008.0);
        assert_eq!(bottom.scroll_content_lens[&area], 240_008.0);
        let viewport = bottom.scroll_viewports[&area].rect;
        assert_eq!(
            bottom.scroll_offsets[&area],
            240_008.0 - viewport.size.height
        );
        let (index, row) = mounted.last().copied().unwrap();
        assert_eq!(index, 9_999);
        let row_rect = bottom
            .layouts
            .iter()
            .find(|layout| layout.node == row)
            .unwrap()
            .rect;
        assert_eq!(row_rect.height_end(), viewport.height_end() - 4.0);
        assert!(text_primitives(&bottom.scene).len() <= 7);
        assert!(!text_primitives(&bottom.scene).is_empty());
        println!(
            "#275 wgpu count=10000 extent=240008 first_window={first} end_window={}",
            mounted.len()
        );
    }

    #[test]
    fn windowed_walk_paints_preedit_and_drops_it_when_the_row_is_evicted() {
        let mut core = CoreMikui::new().child(
            ScrollArea::windowed(100, std::num::NonZeroU32::new(32).unwrap(), |_| {
                mikui_core::components::TextField::new("").placeholder("Email")
            })
            .class("w-80 h-24"),
        );
        let tree = core.tree_mut();
        let area = tree.get(tree.root()).unwrap().children[0];
        let registry = WgpuRendererRegistry::with_defaults();
        let text = BitmapTextSystem::new();
        let mut cache = WalkCache::new();
        let mut preedit = crate::text_edit::TextEditState::new("");
        preedit.set_composing("日本", Some(6));
        let mut paint = |tree: &mut AppTree, offset, field| {
            let offsets = HashMap::from([(area, offset)]);
            let options = WalkOptions {
                viewport: Size::new(320.0, 120.0),
                theme: WgpuTheme::default(),
                text_system: &text,
                slug_font_id: None,
                slug_font_id_bold: None,
                slug_font_id_medium: None,
                caret_visible: true,
                focus_ring_fade_delta: 1.0,
                scroll_offsets: &offsets,
                hovered_node: None,
                armed_node: None,
                focused_node: field,
                root_backdrop: None,
                blend_space: BlendSpace::Linear,
            };
            walk_app_tree_windowed_with_preedit(
                tree,
                &registry,
                &options,
                Some(&mut cache),
                false,
                field.map(|node| PreeditPaint {
                    node,
                    state: &preedit,
                    show_caret: true,
                }),
            )
            .unwrap()
            .0
        };

        paint(tree, 0.0, None);
        let row = tree.mounted_windowed_rows(area)[0].1;
        let field = tree.get(row).unwrap().children[0];
        tree.focus_text_field(field);
        let composing = paint(tree, 0.0, Some(field));
        assert!(text_primitives(&composing.scene)
            .iter()
            .any(|text| text.content == "日本"));
        assert_eq!(
            text_primitives(&composing.scene)
                .iter()
                .filter(|text| text.content == "Email")
                .count(),
            tree.mounted_windowed_rows(area).len() - 1,
        );

        let scrolled = paint(tree, f32::MAX, Some(field));
        assert!(tree.get(field).is_none());
        assert!(tree.focused_text_field().is_none());
        assert!(!text_primitives(&scrolled.scene)
            .iter()
            .any(|text| text.content == "日本"));
        assert!(text_primitives(&scrolled.scene)
            .iter()
            .any(|text| text.content == "Email"));
    }

    fn text_primitives(scene: &Scene) -> Vec<&PrimitiveText> {
        scene
            .primitives
            .iter()
            .filter_map(|p| match p {
                Primitive::Text(t) => Some(t),
                _ => None,
            })
            .collect()
    }

    #[test]
    fn empty_tree_emits_no_primitives() {
        let core = CoreMikui::new();
        let out = walk(&core);
        assert!(
            out.scene.primitives.is_empty(),
            "expected zero primitives, got {:?}",
            out.scene.primitives.len()
        );
        assert!(out.hit_tests.is_empty());
        assert!(out.layouts.is_empty());
    }

    #[test]
    fn clicking_tabs_second_tab_swaps_which_panels_text_actually_paints() {
        // #581 review: every other Tabs test (walker's own `measure_
        // custom` test, `bridge`'s `TabsRenderer` tests, `pointer`'s
        // `dispatch_custom_click` test) checks a tree mutation in
        // isolation — this is the one end-to-end proof that clicking a
        // tab, then walking the tree again from scratch, actually stops
        // painting panel 0's text and starts painting panel 1's: that
        // `set_class`'s re-resolve, `mikui_layout::flex::is_visible`'s
        // hidden-subtree exclusion, and this crate's own paint pass all
        // agree, with no stale cache in the way.
        use mikui_core::components::{Mikui as CoreMikui, Tabs};
        use mikui_core::prelude::{Text as CoreText, View};

        let mut core = CoreMikui::new().child(
            Tabs::new()
                .tab(
                    "Account",
                    View::new().child(CoreText::new("account panel content")),
                )
                .tab(
                    "Password",
                    View::new().child(CoreText::new("password panel content")),
                ),
        );

        let before = walk(&core);
        assert!(
            text_primitives(&before.scene)
                .iter()
                .any(|t| t.content == "account panel content"),
            "tab 0 is selected by default, its panel must paint"
        );
        assert!(
            !text_primitives(&before.scene)
                .iter()
                .any(|t| t.content == "password panel content"),
            "tab 1's panel must not paint while hidden"
        );

        let root = core.tree().get(core.tree().root()).unwrap();
        let wrapper = root.children[0];
        let bar = core.tree().get(wrapper).unwrap().children[0];
        let bar_rect = before
            .hit_tests
            .iter()
            .find(|h| h.node == bar)
            .expect("the tabs bar must register a hit entry")
            .rect;

        let result = pointer::dispatch_custom_click(
            core.tree_mut(),
            bar,
            bar_rect,
            Point::new(
                bar_rect.origin.x + bar_rect.size.width - 1.0,
                bar_rect.origin.y,
            ),
        );
        assert!(result.is_some(), "tabs must be dynamically activated");

        let after = walk(&core);
        assert!(
            !text_primitives(&after.scene)
                .iter()
                .any(|t| t.content == "account panel content"),
            "tab 0's panel must stop painting once it's no longer selected"
        );
        assert!(
            text_primitives(&after.scene)
                .iter()
                .any(|t| t.content == "password panel content"),
            "tab 1's panel must paint now that it's selected"
        );
    }

    #[test]
    fn opening_then_picking_a_select_option_swaps_which_labels_actually_paint() {
        // #581 review (same reasoning as Tabs' own
        // `clicking_tabs_second_tab_swaps_which_panels_text_actually_
        // paints` above): every other `Select` test checks a tree
        // mutation in isolation — this proves clicking the trigger, then
        // clicking an option row, each actually change what this
        // crate's own paint pass emits, with no stale cache in the way.
        use mikui_core::components::{Mikui as CoreMikui, Select};

        let mut core = CoreMikui::new().child(
            Select::native("Fruit")
                .option("Light")
                .option("Dark")
                .option("System")
                .selected(0),
        );

        let before = walk(&core);
        assert!(
            text_primitives(&before.scene)
                .iter()
                .any(|t| t.content == "Light"),
            "the closed trigger must show the selected option's label"
        );
        assert!(
            !text_primitives(&before.scene)
                .iter()
                .any(|t| t.content == "Dark"),
            "a closed select must not paint any option row"
        );

        let select = the_select(&mut core);
        let hit_rect = before
            .hit_tests
            .iter()
            .find(|h| h.node == select)
            .expect("select must register a hit entry")
            .rect;

        // A release inside the trigger's own band opens the list.
        let opened = pointer::dispatch_custom_click(
            core.tree_mut(),
            select,
            hit_rect,
            Point::new(hit_rect.origin.x + 10.0, hit_rect.origin.y + 10.0),
        );
        assert!(opened.is_some(), "select must be dynamically activated");

        let after_open = walk(&core);
        assert!(
            text_primitives(&after_open.scene)
                .iter()
                .any(|t| t.content == "Dark"),
            "an open select must paint every option row"
        );
        let popup = after_open
            .hit_tests
            .iter()
            .filter(|h| h.node == select)
            .find_map(|h| h.value_rect)
            .expect("an open native select has a popup");

        // A release in the second option row ("Dark") commits it and
        // closes the list again.
        let row_height = core
            .tree()
            .presentation::<mikui_style::element::ChoiceField>(select)
            .expect("a native select's look")
            .row_height;
        let row = Point::new(popup.origin.x + 10.0, popup.origin.y + row_height * 1.5);
        let picked = pointer::dispatch_custom_hit(
            core.tree_mut(),
            pointer::ClickHit {
                node: select,
                rect: hit_rect,
                value_rect: Some(popup),
                local_cursor: None,
                action: None,
            },
            row,
        );
        assert!(picked.is_some());

        let after_pick = walk(&core);
        assert!(
            text_primitives(&after_pick.scene)
                .iter()
                .any(|t| t.content == "Dark"),
            "the trigger must now show the newly committed label"
        );
        assert!(
            !text_primitives(&after_pick.scene)
                .iter()
                .any(|t| t.content == "System"),
            "the list must be closed again after committing"
        );
    }

    #[test]
    fn narrow_compact_chart_at_fractional_origin_paints_its_tooltip() {
        use mikui_core::components::{chart::ChartDisplay, Chart};
        use mikui_core::headless::{ChartData, ChartKind, ChartSeries};

        let data = ChartData::new(
            ["Jan", "Feb"],
            vec![ChartSeries::new("x", "Sales", [0, 0, 1], [1., 2.])],
        )
        .unwrap();
        let core = CoreMikui::new().child(
            View::new()
                .class("w-full flex flex-col items-center")
                .child(
                    Chart::new("Sales", ChartKind::Bar, data)
                        .class("w-28")
                        .display(ChartDisplay {
                            tooltip: true,
                            ..Default::default()
                        }),
                ),
        );
        let tree = core.tree();
        let wrapper = tree.get(tree.root()).unwrap().children[0];
        let chart = tree.get(wrapper).unwrap().children[0];
        let registry = WgpuRendererRegistry::with_defaults();
        let text = BitmapTextSystem::new();
        let options = WalkOptions {
            viewport: Size::new(127.9, 300.0),
            theme: WgpuTheme::default(),
            text_system: &text,
            slug_font_id: None,
            slug_font_id_bold: None,
            slug_font_id_medium: None,
            caret_visible: true,
            focus_ring_fade_delta: 1.0,
            scroll_offsets: &HashMap::new(),
            hovered_node: Some(chart),
            armed_node: None,
            focused_node: None,
            root_backdrop: None,
            blend_space: BlendSpace::Linear,
        };
        let output = walk_app_tree(tree, &registry, &options).unwrap();
        let plot = output
            .hit_tests
            .iter()
            .find(|hit| hit.node == chart)
            .unwrap()
            .rect;
        assert!(
            plot.width_end() - plot.size.width < plot.origin.x,
            "fractional-origin fixture"
        );
        assert!(text_primitives(&output.scene)
            .iter()
            .any(|text| text.content == "Jan"));
    }

    #[test]
    fn composed_card_clips_ordinary_hits_but_lets_select_popup_escape() {
        use mikui_core::components::{
            select::{open, SelectOption},
            Card, Select,
        };

        let mut core = CoreMikui::new().child(
            Card::new()
                .spacing(0)
                .class("w-64 h-12")
                .child(
                    Select::native("Fruit")
                        .item(SelectOption::new("apple", "Apple"))
                        .item(SelectOption::new("banana", "Banana")),
                )
                .child(Button::new("Beyond card").on_press(|| {})),
        );
        let tree = core.tree();
        let card = tree.get(tree.root()).unwrap().children[0];
        let select = tree.nodes().find(|node| {
            matches!(&node.kind, NodeKind::Custom { type_name, .. } if type_name == "select")
        }).unwrap().id;
        let button = tree.nodes().find(|node| {
            matches!(&node.kind, NodeKind::Button(props) if props.label == "Beyond card")
        }).unwrap().id;
        open(core.tree_mut(), select);
        let output = walk(&core);
        let card_rect = output
            .layouts
            .iter()
            .find(|frame| frame.node == card)
            .unwrap()
            .rect;
        let list = output
            .hit_tests
            .iter()
            .find(|hit| hit.node == select && hit.value_rect.is_some())
            .unwrap();
        let option = Point::new(list.rect.center().x, list.rect.height_end() - 10.0);
        assert!(option.y > card_rect.height_end());
        assert_eq!(
            crate::pointer::hit_test(&output.hit_tests, option)
                .unwrap()
                .node,
            select
        );
        let ordinary = output
            .hit_tests
            .iter()
            .find(|hit| hit.node == button)
            .unwrap();
        assert_eq!(ordinary.clip_rect, Some(card_rect));
        let mut depth = 0;
        for primitive in &output.scene.primitives {
            match primitive {
                Primitive::PushClip(_) | Primitive::PushClipRounded(..) => depth += 1,
                Primitive::PopClip => depth -= 1,
                Primitive::Text(text) if text.content == "Banana" => {
                    assert_eq!(depth, 0, "menu paint escapes the card's rounded clip");
                    return;
                }
                _ => {}
            }
        }
        panic!("missing visible menu text");
    }

    #[test]
    fn select_highlight_rect_accounts_for_group_headings_and_small_trigger() {
        use mikui_core::components::select::{open, SelectOption};
        use mikui_core::components::{Mikui as CoreMikui, Select};

        let row_h = crate::components::SELECT_OPTION_ROW_HEIGHT_PX;
        let bounds = Rect::new(Point::new(10.0, 100.0), Size::new(200.0, 300.0));

        // The native popup scrolls its own window, so keep its trigger in view.
        let mut core =
            CoreMikui::new().child(Select::native("Fruit").item(SelectOption::new("a", "A")));
        let id = core.tree().get(core.tree().root()).unwrap().children[0];
        open(core.tree_mut(), id);
        assert_eq!(select_highlight_rect(core.tree(), id, bounds), Some(bounds));

        // Group headings in a native popup also leave the trigger in place.
        let mut core = CoreMikui::new().child(
            Select::native("Food")
                .group(
                    "Fruits",
                    [SelectOption::new("a", "A"), SelectOption::new("b", "B")],
                )
                .selected(1),
        );
        let id = core.tree().get(core.tree().root()).unwrap().children[0];
        open(core.tree_mut(), id);
        let r = select_highlight_rect(core.tree(), id, bounds).unwrap();
        assert_eq!(r, bounds);

        let NodeKind::Custom { props, .. } = &core.tree().get(id).unwrap().kind else {
            unreachable!()
        };
        let r = in_flow_highlight_rect(props, bounds).unwrap();
        assert_eq!(
            r.origin.y,
            100.0 + crate::components::SELECT_TRIGGER_HEIGHT_PX + 2.0 * row_h
        );
        assert_eq!(r.size.height, row_h);

        // Embedded controls retain their small in-flow geometry.
        let mut core = CoreMikui::new().child(
            Select::native("Size")
                .option("A")
                .option("B")
                .small(true)
                .selected(1),
        );
        let id = core.tree().get(core.tree().root()).unwrap().children[0];
        open(core.tree_mut(), id);
        assert_eq!(select_highlight_rect(core.tree(), id, bounds), Some(bounds));
        let NodeKind::Custom { props, .. } = &core.tree().get(id).unwrap().kind else {
            unreachable!()
        };
        let r = in_flow_highlight_rect(props, bounds).unwrap();
        assert_eq!(r.origin.y, 100.0 + 32.0 + row_h);
    }

    #[test]
    fn text_node_emits_one_text_primitive() {
        let core = CoreMikui::new().child(CoreText::new("hello").variant(TextVariant::Heading1));
        let out = walk(&core);
        let texts = text_primitives(&out.scene);
        assert_eq!(texts.len(), 1);
        assert_eq!(texts[0].content, "hello");
        // Heading1 should resolve to a larger font than the body baseline.
        assert!(texts[0].style.font_size_px >= 24.0);
        // Text node records a single layout entry.
        assert_eq!(out.layouts.len(), 1);
        assert_eq!(out.layouts[0].node, texts_first_node(&core));
    }

    /// #434: `font-semibold`/`font-bold` must resolve to
    /// [`FontWeight::Bold`] on the painted `Text` primitive, and a plain
    /// node (no weight class) must stay [`FontWeight::Regular`] — the
    /// structural gap this issue reports is exactly `ResolvedStyle::
    /// font_semibold` being parsed but never reaching here.
    #[test]
    fn font_weight_class_resolves_to_bold_text_style() {
        let core = CoreMikui::new()
            .child(CoreText::new("Team members").class("font-semibold"))
            .child(CoreText::new("Invite teammates to collaborate."));
        let out = walk(&core);
        let texts = text_primitives(&out.scene);
        assert_eq!(texts.len(), 2);
        assert_eq!(texts[0].style.weight, FontWeight::Bold);
        assert_eq!(texts[1].style.weight, FontWeight::Regular);
    }

    /// #440: `font-medium` must resolve to [`FontWeight::Medium`] on the
    /// painted `Text` primitive for a generic `Text` node — distinct from
    /// `font-semibold`/`font-bold` (resolve to `Bold`, see
    /// `font_weight_class_resolves_to_bold_text_style` above) and from the
    /// themed `Button` label (already `Medium` unconditionally, #434; no
    /// class needed there).
    #[test]
    fn font_medium_class_resolves_to_medium_text_style() {
        let core = CoreMikui::new()
            .child(CoreText::new("Section label").class("font-medium"))
            .child(CoreText::new("Body copy."));
        let out = walk(&core);
        let texts = text_primitives(&out.scene);
        assert_eq!(texts.len(), 2);
        assert_eq!(texts[0].style.weight, FontWeight::Medium);
        assert_eq!(texts[1].style.weight, FontWeight::Regular);
    }

    /// #528: `leading-none` makes the line exactly the font size; without
    /// it a 14px text takes its paired 20px line.
    #[test]
    fn leading_none_class_resolves_line_height_to_exactly_the_font_size() {
        let core = CoreMikui::new()
            .child(CoreText::new("Team members").class("text-sm leading-none"))
            .child(CoreText::new("Invite teammates to collaborate.").class("text-sm"));
        let out = walk(&core);
        let texts = text_primitives(&out.scene);
        assert_eq!(texts.len(), 2);
        assert_eq!(texts[0].style.font_size_px, 14.0);
        assert_eq!(
            texts[0].style.line_height_px, 14.0,
            "leading-none must make line-height exactly the font-size, got {}",
            texts[0].style.line_height_px
        );
        assert_eq!(texts[1].style.line_height_px, 20.0);
    }

    /// #528: end-to-end header-layout coverage for `leading-none`: the
    /// title's box is exactly its font size, so the description sits
    /// `title_line_height + gap-2` below the header's top.
    #[test]
    fn leading_none_title_shrinks_the_header_box_the_description_sits_in() {
        let core = CoreMikui::new().child(
            View::new()
                .class("flex flex-col gap-2")
                .child(CoreText::new("Team members").class("font-semibold text-sm leading-none"))
                .child(CoreText::new("Invite teammates to collaborate.").class("text-sm")),
        );
        let out = walk(&core);
        let node_for = |content: &str| -> NodeId {
            out.layouts
                .iter()
                .find(|l| {
                    core.tree().get(l.node).is_some_and(
                        |n| matches!(&n.kind, NodeKind::Text(t) if t.content == content),
                    )
                })
                .map(|l| l.node)
                .unwrap_or_else(|| panic!("no layout for Text node with content {content:?}"))
        };
        let layout_for = |node: NodeId| {
            out.layouts
                .iter()
                .find(|l| l.node == node)
                .unwrap_or_else(|| panic!("no layout entry for {node:?}"))
        };

        let title_layout = layout_for(node_for("Team members"));
        assert_eq!(
            title_layout.rect.size.height, 14.0,
            "leading-none title box must be exactly its 14px font-size tall"
        );

        let description_layout = layout_for(node_for("Invite teammates to collaborate."));
        assert_eq!(
            description_layout.rect.origin.y, 22.0,
            "description must sit exactly title_height(14) + gap-2(8) below \
             the header's top, got {}",
            description_layout.rect.origin.y
        );
    }

    /// #434 review follow-up: `render_button` always paints its label at
    /// `WgpuTheme::button_style`'s `FontWeight::Medium`, regardless of any
    /// class-resolved weight on the `Button` node itself (`font-semibold`
    /// on a `Button` is meaningless today — themed widgets don't consume
    /// `ResolvedStyle` for their label weight at all). `measure_button`
    /// must agree: if it resolved weight from the node's own class instead
    /// of the fixed `Medium` `render_button` actually paints with, a
    /// `Button` with `font-semibold` would reserve bold-width layout space
    /// while painting at medium width — layout and paint disagreeing about
    /// what the button actually looks like.
    #[test]
    fn button_label_weight_and_measured_width_ignore_the_nodes_own_class() {
        let plain = CoreMikui::new().child(
            Button::new("Ok")
                .variant(ButtonVariant::Primary)
                .on_press(|| {}),
        );
        let classed = CoreMikui::new().child(
            Button::new("Ok")
                .variant(ButtonVariant::Primary)
                .class("font-semibold")
                .on_press(|| {}),
        );
        let plain_out = walk(&plain);
        let classed_out = walk(&classed);

        let plain_weight = text_primitives(&plain_out.scene)[0].style.weight;
        let classed_weight = text_primitives(&classed_out.scene)[0].style.weight;
        assert_eq!(plain_weight, FontWeight::Medium);
        assert_eq!(
            classed_weight,
            FontWeight::Medium,
            "a Button's own font-semibold class must not change its \
             painted label weight away from the theme's fixed Medium"
        );

        assert_eq!(
            plain_out.layouts[0].rect.size.width, classed_out.layouts[0].rect.size.width,
            "measure_button must reserve the same width regardless of the \
             node's own class, since render_button never varies by it either"
        );
    }

    /// Focused regression for the reviewer's #179 repro: a character-count
    /// estimate reserved 2 lines for "Accessibility configuration
    /// preferences" as a Heading1 at 1280x720 @ ui_scale 3 (viewport
    /// 426.67x240, the same folding `WgpuApp::set_ui_scale` does), while
    /// the real bitmap layout needs 3 — `tessellate_text`'s
    /// `max_lines = floor(rect.height / line_height)` clamp then silently
    /// dropped the third line. Asserts the walker's reserved height
    /// matches the real, *unclamped* text-system layout exactly, so no
    /// line can ever be clamped away — independent of what the exact
    /// line count happens to be for this string/font/width combination.
    #[test]
    fn render_text_never_under_reserves_height_for_a_wrapped_heading() {
        let viewport = Size::new(1280.0 / 3.0, 720.0 / 3.0);
        let core = CoreMikui::new().child(
            CoreText::new("Accessibility configuration preferences").variant(TextVariant::Heading1),
        );
        let registry = WgpuRendererRegistry::with_defaults();
        let text_system = BitmapTextSystem::new();
        let options = WalkOptions {
            viewport,
            theme: WgpuTheme::default(),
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
        let out = walk_app_tree(core.tree(), &registry, &options).expect("walk");

        let text = text_primitives(&out.scene)[0];
        let line_height = text.style.line_height_px.max(1.0);
        let reserved_lines = ((text.rect.size.height / line_height).round() as usize).max(1);

        let spec = LayoutSpec {
            font_id: FontId::BITMAP,
            font_generation: 0,
            font_size_px: text.style.font_size_px,
            line_height_px: line_height,
            align: map_align(text.style.align),
            max_lines: None,
            hinting: HintingMode::None,
            variations: VariationSettings::empty(),
            synthesis_flags: 0,
        };
        let unclamped_runs = text_system.layout(&text.content, &spec, Some(text.rect.size.width));

        assert!(
            unclamped_runs.len() > 1,
            "this repro must actually wrap into more than one line, or it \
             isn't exercising the bug it regresses — got {} line(s) at \
             width {}",
            unclamped_runs.len(),
            text.rect.size.width
        );
        assert_eq!(
            reserved_lines,
            unclamped_runs.len(),
            "render_text reserved {reserved_lines} line(s) but the real, \
             unclamped layout needs {} — tessellate_text's max_lines clamp \
             would silently drop the rest",
            unclamped_runs.len()
        );
    }

    #[test]
    fn leading_none_wins_over_the_paired_line() {
        let style = ResolvedStyle {
            leading_none: true,
            ..ResolvedStyle::default()
        };
        assert_eq!(resolved_line_height_px(14.0, &style, None), 14.0);
    }

    /// #505 review follow-up: `text_border_insets_px` must add the
    /// hairline to exactly the edges a `Text` leaf's own `border-t`/
    /// `border-b` name (and both, for the all-sides `border` flag), never
    /// the other, and nothing at all when neither is set.
    #[test]
    fn text_border_insets_px_resolves_the_right_edges() {
        let hairline = 1.0;
        let mut style = ResolvedStyle::default();
        assert_eq!(text_border_insets_px(&style, hairline), (0.0, 0.0));

        style.border_bottom = true;
        assert_eq!(text_border_insets_px(&style, hairline), (0.0, hairline));

        style.border_bottom = false;
        style.border_top = true;
        assert_eq!(text_border_insets_px(&style, hairline), (hairline, 0.0));

        style.border_top = false;
        style.border = true;
        assert_eq!(
            text_border_insets_px(&style, hairline),
            (hairline, hairline)
        );
    }

    /// #513 review follow-up: `rounded_corner_inset` must reproduce the
    /// standard circle-corner formula exactly at its boundary cases
    /// (`0` at the straight-edge tip, `0` once `edge_dist` reaches the
    /// radius — no cut needed past the corner) and land at a specific,
    /// hand-computed value at the reviewer's own 35px-offset repro: a
    /// radius-8 corner, 2px down from the straight edge, insets by
    /// `8 - sqrt(64 - 36) = 8 - sqrt(28) ≈ 2.7085`.
    #[test]
    fn rounded_corner_inset_matches_the_circle_formula() {
        assert_eq!(rounded_corner_inset(0.0, 8.0), 8.0);
        assert_eq!(rounded_corner_inset(8.0, 8.0), 0.0);
        assert!(
            (rounded_corner_inset(2.0, 8.0) - 2.7085).abs() < 0.001,
            "got {}",
            rounded_corner_inset(2.0, 8.0)
        );
        // Past the radius, the straight edge has already taken over —
        // clamped flat to the same `0.0` as exactly at the radius.
        assert_eq!(rounded_corner_inset(100.0, 8.0), 0.0);
    }

    fn texts_first_node(core: &CoreMikui) -> NodeId {
        let root = core.tree().get(core.tree().root()).expect("root");
        root.children[0]
    }

    /// #432: a bare `Text` leaf's own `px-*`/`py-*`/`border-b` previously
    /// had no render-side effect at all — `render_text` always drew the
    /// glyphs across its full laid-out rect, and no `NodeKind` painted a
    /// directional border (`border_top`/`border_bottom` parsed into
    /// `ResolvedStyle` but never consumed). Confirms both land together:
    /// the `Text` primitive's own rect is inset by the leaf's padding, and
    /// `border-b` paints a hairline `Quad` flush with the padded box's
    /// bottom edge, in the theme's `border` color.
    #[test]
    fn text_leaf_padding_and_border_bottom_inset_the_glyph_rect_and_paint_a_hairline() {
        let core = CoreMikui::new().child(CoreText::new("hi").class("px-2 py-1 border-b"));
        let out = walk(&core);

        let text_node = texts_first_node(&core);
        let layout_rect = out
            .layouts
            .iter()
            .find(|l| l.node == text_node)
            .map(|l| l.rect)
            .expect("Text node has a layout rect");

        let glyph_rect = text_primitives(&out.scene)[0].rect;

        const PAD_X: f32 = 8.0; // px-2 = 2 * TAILWIND_UNIT_PX (4px)
        const PAD_Y: f32 = 4.0; // py-1 = 1 * 4px
        assert!(
            (glyph_rect.origin.x - (layout_rect.origin.x + PAD_X)).abs() < 0.01
                && (glyph_rect.origin.y - (layout_rect.origin.y + PAD_Y)).abs() < 0.01,
            "the glyph rect must be inset by the leaf's own padding from \
             its laid-out box: layout={layout_rect:?}, glyph={glyph_rect:?}"
        );
        // Width tolerance widened past the position assertion's 0.01 above
        // (#439 review round 3, mechanism replaced in round 4): the glyph
        // rect's width comes from `LayoutResult::text_content_width_px`
        // (the exact value `mikui_layout::flex`'s `Text` arm measured
        // against — `WIDTH_RECOVERY_EPSILON_PX` slack included), not from
        // subtracting padding back out of `layout_rect.size.width` — the
        // two are no longer required to agree to the same ulp (this real
        // measurer happens to echo its width argument back regardless, so
        // here they still land close; `mikui_layout`'s own `FakeMeasure`-
        // based tests are where that stops holding — see the `Text` arm's
        // own doc comment). Height carries no such epsilon, so it stays
        // exact.
        let theme = WgpuTheme::default();
        let hairline = theme.tokens.spacing.stroke_width_hairline;
        // #505 review follow-up: `border-b` now also grows the leaf's own
        // laid-out box by `hairline` (a CSS auto-height box's border sits
        // outside its padding, not inside the content area — see
        // `text_border_insets_px`), so the glyph rect shrinks by the
        // padding *and* this border inset, not padding alone.
        assert!(
            (glyph_rect.size.width - (layout_rect.size.width - PAD_X * 2.0)).abs() < 0.1
                && (glyph_rect.size.height - (layout_rect.size.height - PAD_Y * 2.0 - hairline))
                    .abs()
                    < 0.01,
            "the glyph rect must shrink by the padding (both axes) and the \
             border-b inset (height only) too: layout={layout_rect:?}, \
             glyph={glyph_rect:?}"
        );

        let border_color = theme.tokens.border;
        let bottom_quad = out
            .scene
            .primitives
            .iter()
            .find_map(|p| match p {
                Primitive::Quad(q) if q.fill == border_color && q.stroke.is_none() => Some(*q),
                _ => None,
            })
            .expect("border-b must push a filled hairline Quad in the theme's border color");
        assert!(
            (bottom_quad.rect.origin.y
                - (layout_rect.origin.y + layout_rect.size.height - hairline))
                .abs()
                < 0.01,
            "the hairline must sit flush with the padded box's bottom \
             edge: quad={bottom_quad:?}, layout={layout_rect:?}"
        );
        assert!(
            (bottom_quad.rect.size.width - layout_rect.size.width).abs() < 0.01,
            "the hairline must span the box's full width: {bottom_quad:?}"
        );
    }

    #[test]
    fn decorated_text_retains_the_fallback_scalar_for_each_positioned_outline() {
        use mikui_text::CompositeTextSystem;

        const LATO: &[u8] =
            include_bytes!("../../../crates/text/tests/fixtures/lato/Lato-Regular.ttf");
        let mut text_system = CompositeTextSystem::new();
        let font_id = text_system
            .register_sfnt_face(std::sync::Arc::from(LATO.to_vec().into_boxed_slice()), 0)
            .expect("Lato registers");

        let mut core = CoreMikui::new().child(CoreText::new("Résumé"));
        let id = core.tree().get(core.tree().root()).unwrap().children[0];
        core.tree_mut()
            .set_presentation(id, mikui_style::element::Underline::offset(3.));
        let registry = WgpuRendererRegistry::with_defaults();
        let options = WalkOptions {
            viewport: Size::new(800.0, 600.0),
            theme: WgpuTheme::default(),
            text_system: &text_system,
            slug_font_id: Some(font_id),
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
        let out = walk_app_tree(core.tree(), &registry, &options).expect("walk");

        let mut scalars = String::new();
        for primitive in &out.scene.primitives {
            if let Primitive::PositionedText { run, .. } = primitive {
                for glyph in &run.glyphs {
                    scalars.push(glyph.fallback_char.expect("fallback scalar"));
                }
            }
        }
        assert_eq!(scalars, "Résumé");
    }

    /// #439 review round 1: a real font's glyph advances almost never land
    /// on exact f32 multiples the way `FakeMeasure`'s fixed-8px-per-char
    /// model (and `BitmapTextSystem`'s fixed-advance bitmap glyphs) do —
    /// which is exactly why this bug survived this crate's other `#432`
    /// coverage above. `layout_subtree_inner`'s `Text` arm (`mikui_layout
    /// ::flex`) recovers the width to measure "Save changes" against by
    /// subtracting `px-6`'s padding back out of an `avail_width` that is
    /// itself `content_width + padding` one or more float additions
    /// upstream (a Row hands this leaf exactly its own forced basis). f32
    /// addition then subtraction of the same operand isn't always its own
    /// exact inverse: with Lato's real metrics, the recovered width landed
    /// a hair below "Save changes"'s own natural width and forced an
    /// unwanted second line even in an 800px-wide row with hundreds of
    /// spare pixels — this reproduces that exact repro against the real
    /// `WgpuLeafMeasure`/`CompositeTextSystem` path (not a mock measurer),
    /// and regresses the `mikui_layout::flex::WIDTH_RECOVERY_EPSILON_PX`
    /// fix for it (the layout-time half of `#432`'s round-trip-rounding
    /// bug; see `a_text_leafs_layout_and_render_time_line_counts_must_agree_with_a_real_font`
    /// below for the render-time half the round 2 review found).
    #[test]
    fn px_padding_on_a_text_leaf_does_not_force_an_unwanted_wrap_with_a_real_font() {
        use mikui_text::CompositeTextSystem;

        const LATO: &[u8] =
            include_bytes!("../../../crates/text/tests/fixtures/lato/Lato-Regular.ttf");
        let mut text_system = CompositeTextSystem::new();
        let font_id = text_system
            .register_sfnt_face(std::sync::Arc::from(LATO.to_vec().into_boxed_slice()), 0)
            .expect("Lato registers");

        let core = CoreMikui::new().child(
            View::new()
                .class("flex")
                .child(CoreText::new("Save changes").class("px-6")),
        );
        let registry = WgpuRendererRegistry::with_defaults();
        let options = WalkOptions {
            viewport: Size::new(800.0, 600.0),
            theme: WgpuTheme::default(),
            text_system: &text_system,
            slug_font_id: Some(font_id),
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
        let out = walk_app_tree(core.tree(), &registry, &options).expect("walk");

        let texts = text_primitives(&out.scene);
        assert_eq!(texts.len(), 1);
        let line_height = texts[0].style.line_height_px;
        assert!(
            (texts[0].rect.size.height - line_height).abs() < 0.5,
            "\"Save changes\" with px-6 in an 800px-wide row must stay on \
             one line ({line_height}px tall) — got {:?}, which is the #439 \
             review round-trip-rounding regression (an unwanted wrap even \
             though the row has ample width)",
            texts[0].rect
        );
    }

    /// #439 review round 3: round 2 removed `render_text`'s own
    /// independent epsilon, leaving `content_rect`'s width recovered by a
    /// *plain* add-then-subtract round trip through `pad_x * 2.0` against
    /// `mikui_layout::flex`'s own `Text` arm — assumed "close enough" for
    /// any real font metric. False in general: f32 addition then
    /// subtraction of the same operand is not *always* its own exact
    /// inverse, and this real font's own metrics for "3 members · 2
    /// pending invites" + `px-6` at a viewport width of 258.44598px land
    /// close enough to a wrap boundary that the two independently-rounded
    /// reconstructions (layout's vs. `render_text`'s) actually disagreed —
    /// layout reserved a single 20px line, but render's recovered content
    /// width needed two, silently losing the second line of text (the
    /// opposite failure from round 1's blank line). Round 3's fix stored
    /// the leaf's own box width as `avail_width` verbatim so `render_text`
    /// could replay the identical formula — provably bit-identical, but at
    /// the cost of discarding whatever width the measurer actually
    /// reported for the leaf's own box, breaking shrink-to-fit sizing
    /// against `mikui_layout`'s own test measurer (round 4). The fix that
    /// stuck: thread the exact measured width through `LayoutResult::
    /// text_content_width_px` instead, a side channel `render_text` reads
    /// directly with no arithmetic of its own — bit-identical by
    /// construction, with the leaf's own box width (what `LayoutResult::
    /// get` reports) left to whatever the measurer decided, not
    /// substituted.
    ///
    /// This drives the real `WgpuLeafMeasure`/`CompositeTextSystem` path
    /// (not a mock measurer) at the exact reported repro width, then scans
    /// a wide band of further fractional widths with the same content —
    /// each one independently re-laying-out the rendered `Text`
    /// primitive's own content/width, mirroring exactly what
    /// `tessellate_text` does — to confirm layout's and render's line
    /// counts agree everywhere in the band, not just at one lucky point.
    #[test]
    fn a_text_leafs_layout_and_render_time_line_counts_must_agree_across_a_width_scan_with_a_real_font(
    ) {
        use mikui_text::CompositeTextSystem;
        const LATO: &[u8] =
            include_bytes!("../../../crates/text/tests/fixtures/lato/Lato-Regular.ttf");
        let mut text_system = CompositeTextSystem::new();
        let font_id = text_system
            .register_sfnt_face(std::sync::Arc::from(LATO.to_vec().into_boxed_slice()), 0)
            .expect("Lato registers");

        let check_width = |w: f32, text_system: &CompositeTextSystem| -> (usize, usize) {
            let core = CoreMikui::new()
                .child(CoreText::new("3 members · 2 pending invites").class("px-6"));
            let registry = WgpuRendererRegistry::with_defaults();
            let options = WalkOptions {
                viewport: Size::new(w, 600.0),
                theme: WgpuTheme::default(),
                text_system,
                slug_font_id: Some(font_id),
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
            let out = walk_app_tree(core.tree(), &registry, &options).expect("walk");
            let texts = text_primitives(&out.scene);
            let t = texts[0];
            let line_height = t.style.line_height_px;
            let layout_lines = (t.rect.size.height / line_height).round() as usize;

            // Mirrors `tessellate_text`'s own re-layout call exactly: same
            // spec, same content, same primitive width it was actually given.
            let spec = LayoutSpec {
                font_id,
                font_generation: 0,
                font_size_px: t.style.font_size_px,
                line_height_px: line_height,
                align: map_align(t.style.align),
                max_lines: None,
                hinting: HintingMode::None,
                variations: VariationSettings::empty(),
                synthesis_flags: 0,
            };
            let runs = text_system.layout(&t.content, &spec, Some(t.rect.size.width));
            let mut baselines: Vec<f32> = Vec::new();
            for run in &runs {
                if !baselines
                    .iter()
                    .any(|b: &f32| (*b - run.line_y_baseline_px).abs() < f32::EPSILON)
                {
                    baselines.push(run.line_y_baseline_px);
                }
            }
            (layout_lines, baselines.len().max(1))
        };

        // The exact repro from the review.
        let (layout_lines, render_lines) = check_width(258.44598, &text_system);
        assert_eq!(
            render_lines, layout_lines,
            "at the reported repro width, render's re-layout ({render_lines} \
             lines) must agree with what layout already reserved \
             ({layout_lines} lines)"
        );

        // A wide band of further fractional widths, to confirm this isn't
        // a one-off coincidence this exact literal happens to dodge.
        let mut w = 150.0_f32;
        while w <= 350.0 {
            let (layout_lines, render_lines) = check_width(w, &text_system);
            assert_eq!(
                render_lines, layout_lines,
                "at viewport width {w}, render-time re-layout decided a \
                 different line count ({render_lines}) than the layout \
                 pass already reserved ({layout_lines}) — the #439 review \
                 round 3 regression (an independently-reconstructed \
                 render-time width disagreeing with layout's own wrap \
                 decision, silently losing a line of text)"
            );
            w += 0.0137; // irrational-ish step to hit many fractional widths
        }
    }

    /// The reference's `input type=time` is at its narrowest 84 px with
    /// 14 px text and 92 px with 16 px text.
    #[test]
    fn a_time_fields_floor_is_the_browsers() {
        const LATO: &[u8] =
            include_bytes!("../../../crates/text/tests/fixtures/lato/Lato-Regular.ttf");
        let mut text_system = mikui_text::CompositeTextSystem::new();
        let font_id = text_system
            .register_sfnt_face(std::sync::Arc::from(LATO.to_vec().into_boxed_slice()), 0)
            .expect("Lato registers");
        let theme = WgpuTheme::default();
        let mut field = mikui_runtime::TextFieldProps::new("10:30:00");
        field.kind = mikui_runtime::TextFieldKind::Time;
        for (viewport_width, expected) in [(900.0, 84.0), (330.0, 92.0)] {
            let measure = WgpuLeafMeasure {
                theme: &theme,
                text_system: &text_system,
                slug_font_id: Some(font_id),
                slug_font_id_bold: None,
                slug_font_id_medium: None,
                viewport_width,
            };
            let floor = measure
                .text_field_min_width(&field, &ResolvedStyle::default())
                .expect("a time field has a floor");
            assert!((floor - expected).abs() <= 1.0, "{viewport_width}: {floor}");
        }
    }

    /// #439 review round 2: adding width recovery slack again at render
    /// time let "Manage profile" fit on one line after layout had reserved
    /// two, leaving a blank line before the `border-b` hairline. The
    /// renderer now uses the width recorded by layout. Position the
    /// fixture at Lato's current wrap threshold so an extra dose of slack
    /// would still reproduce the discrepancy after kerning changes.
    #[test]
    fn a_text_leafs_layout_and_render_time_line_counts_must_agree_with_a_real_font() {
        use mikui_text::CompositeTextSystem;

        const LATO: &[u8] =
            include_bytes!("../../../crates/text/tests/fixtures/lato/Lato-Regular.ttf");
        let mut text_system = CompositeTextSystem::new();
        let font_id = text_system
            .register_sfnt_face(std::sync::Arc::from(LATO.to_vec().into_boxed_slice()), 0)
            .expect("Lato registers");

        const CONTENT: &str = "Manage profile";
        const CLASS: &str = "px-6 border-b";
        let core = CoreMikui::new().child(CoreText::new(CONTENT).class(CLASS));
        let registry = WgpuRendererRegistry::with_defaults();
        let theme = WgpuTheme::default();
        let style = mikui_runtime::style::StyleClass::from_str(CLASS)
            .parse()
            .expect("fixture class parses");
        let measure = WgpuLeafMeasure {
            theme: &theme,
            text_system: &text_system,
            slug_font_id: Some(font_id),
            slug_font_id_bold: None,
            slug_font_id_medium: None,
            viewport_width: 0.0, // Only used to measure text fields.
        };
        let natural_width = measure
            .measure_text(CONTENT, TextVariant::Body, &style, None)
            .size
            .width;
        let (pad_x, _) = mikui_layout::leaf_padding_px(&style);
        // After layout adds its slack, the content width is half an epsilon
        // below the one-line threshold. A second epsilon would fit the text.
        let viewport_width =
            natural_width + 2.0 * pad_x - 1.5 * mikui_layout::WIDTH_RECOVERY_EPSILON_PX;
        let options = WalkOptions {
            viewport: Size::new(viewport_width, 600.0),
            theme,
            text_system: &text_system,
            slug_font_id: Some(font_id),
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
        let out = walk_app_tree(core.tree(), &registry, &options).expect("walk");

        let texts = text_primitives(&out.scene);
        assert_eq!(texts.len(), 1);
        let t = texts[0];
        let line_height = t.style.line_height_px;
        let layout_lines = (t.rect.size.height / line_height).round() as usize;
        assert_eq!(
            layout_lines, 2,
            "this repro only exercises the bug if the layout pass itself \
             wraps \"Manage profile\" to 2 lines at this viewport width — \
             got a rect of {:?}",
            t.rect
        );

        // Mirrors `tessellate_text`'s own re-layout call exactly: same
        // spec, same content, same primitive width it was actually given.
        let spec = LayoutSpec {
            font_id,
            font_generation: 0,
            font_size_px: t.style.font_size_px,
            line_height_px: line_height,
            align: map_align(t.style.align),
            max_lines: None,
            hinting: HintingMode::None,
            variations: VariationSettings::empty(),
            synthesis_flags: 0,
        };
        let runs = text_system.layout(&t.content, &spec, Some(t.rect.size.width));
        let mut baselines: Vec<f32> = Vec::new();
        for run in &runs {
            if !baselines
                .iter()
                .any(|b: &f32| (*b - run.line_y_baseline_px).abs() < f32::EPSILON)
            {
                baselines.push(run.line_y_baseline_px);
            }
        }
        let render_lines = baselines.len().max(1);
        assert_eq!(
            render_lines, layout_lines,
            "render-time re-layout of the \"Manage profile\" primitive \
             (width {}) decided a different line count ({render_lines}) \
             than the layout pass already reserved ({layout_lines}) — the \
             #439 review round 2 regression (an independently re-derived \
             render-time width disagreeing with layout's own wrap decision, \
             leaving a blank line before whatever follows)",
            t.rect.size.width
        );
    }

    /// #453: a `Text` leaf whose `px-*`/`border` padding alone exceeds its
    /// offered width — `mikui_layout::flex`'s `Text` arm clamps
    /// `inner_avail_width` at `WIDTH_RECOVERY_EPSILON_PX`'s own `.max(0.0)`
    /// floor, landing at exactly `0.0` once padding has fully consumed the
    /// box. Before this fix, `measure_sized_text` floored that `Some(0.0)`
    /// up to `Some(1.0)` before handing it to `self.text_system.layout`,
    /// which `mikui_text::composite`'s `w.is_finite() && *w > 0.0` filter
    /// treats as a real (if tiny) constraint — wrapping onto many
    /// single-character lines and reserving that much height — while
    /// `tessellate_text`'s own re-layout of the same stored `Some(0.0)`
    /// (never floored) hit the identical filter and got `None` instead: one
    /// long unconstrained line. Layout reserved far more vertical space than
    /// render ever painted into. Scans the whole band from "padding alone
    /// consumes several times the offered width" up through the boundary
    /// where `inner_avail_width` stops being clamped at exactly `0.0`, to
    /// confirm layout's reserved line count and render's re-derived line
    /// count agree everywhere, not just at one width.
    #[test]
    fn a_text_leafs_layout_and_render_time_line_counts_must_agree_at_a_padding_only_width() {
        use mikui_text::CompositeTextSystem;

        const LATO: &[u8] =
            include_bytes!("../../../crates/text/tests/fixtures/lato/Lato-Regular.ttf");
        let mut text_system = CompositeTextSystem::new();
        let font_id = text_system
            .register_sfnt_face(std::sync::Arc::from(LATO.to_vec().into_boxed_slice()), 0)
            .expect("Lato registers");

        // `px-6` is 24px of padding per side (48px total) — any viewport
        // width at or below that leaves `inner_avail_width` clamped at
        // exactly `0.0` (`mikui_layout::flex::WIDTH_RECOVERY_EPSILON_PX`'s
        // `.max(0.0)` floor).
        const PAD_X_TOTAL_PX: f32 = 48.0;

        let check_width = |w: f32, text_system: &CompositeTextSystem| -> (usize, usize) {
            let core = CoreMikui::new().child(CoreText::new("hello world").class("px-6"));
            let registry = WgpuRendererRegistry::with_defaults();
            let options = WalkOptions {
                viewport: Size::new(w, 600.0),
                theme: WgpuTheme::default(),
                text_system,
                slug_font_id: Some(font_id),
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
            let out = walk_app_tree(core.tree(), &registry, &options).expect("walk");
            let texts = text_primitives(&out.scene);
            let t = texts[0];
            let line_height = t.style.line_height_px;
            let layout_lines = (t.rect.size.height / line_height).round() as usize;

            // Mirrors `tessellate_text`'s own re-layout call exactly: same
            // spec, same content, same primitive width it was actually given.
            let spec = LayoutSpec {
                font_id,
                font_generation: 0,
                font_size_px: t.style.font_size_px,
                line_height_px: line_height,
                align: map_align(t.style.align),
                max_lines: None,
                hinting: HintingMode::None,
                variations: VariationSettings::empty(),
                synthesis_flags: 0,
            };
            let runs = text_system.layout(&t.content, &spec, Some(t.rect.size.width));
            let mut baselines: Vec<f32> = Vec::new();
            for run in &runs {
                if !baselines
                    .iter()
                    .any(|b: &f32| (*b - run.line_y_baseline_px).abs() < f32::EPSILON)
                {
                    baselines.push(run.line_y_baseline_px);
                }
            }
            (layout_lines, baselines.len().max(1))
        };

        // The issue's own repro: a ~40px-wide container, well under `px-6`'s
        // 48px of total horizontal padding.
        let (layout_lines, render_lines) = check_width(40.0, &text_system);
        assert_eq!(
            render_lines, layout_lines,
            "at the reported repro width, render's re-layout ({render_lines} \
             lines) must agree with what layout already reserved \
             ({layout_lines} lines)"
        );
        assert_eq!(
            layout_lines, 1,
            "padding alone consuming the whole box (`inner_avail_width == \
             0.0`) must be treated as unconstrained on both the layout and \
             render side — one overflowing line, not a many-line wrap \
             neither side's rendering ever produces"
        );

        // A band spanning from well below `PAD_X_TOTAL_PX` (padding several
        // times the offered width) up through the boundary where
        // `inner_avail_width` stops being clamped at exactly `0.0`.
        let mut w = 1.0_f32;
        while w <= PAD_X_TOTAL_PX + 5.0 {
            let (layout_lines, render_lines) = check_width(w, &text_system);
            assert_eq!(
                render_lines, layout_lines,
                "at viewport width {w}, render-time re-layout decided a \
                 different line count ({render_lines}) than the layout pass \
                 already reserved ({layout_lines}) — #453: a `Text` leaf \
                 whose padding alone exceeds its offered width must agree \
                 on wrap count between measurement and render"
            );
            w += 0.137; // irrational-ish step to hit many fractional widths
        }
    }

    /// #287 acceptance: `mikui_layout` actually understands `flex`/`gap-*`,
    /// unlike the pre-#287 walker's fixed top-down vertical flow (every
    /// child, row or not, stacked one per line regardless of class). Two
    /// buttons under `flex gap-4` must now sit side by side on the same
    /// row instead of stacking — geometry the old walker could never
    /// produce, so this is a case where the real algorithm's answer is
    /// legitimately different (and more correct) than before.
    #[test]
    fn flex_row_lays_out_children_side_by_side_instead_of_stacking() {
        let core = CoreMikui::new().child(
            View::new()
                .class("flex gap-4")
                .child(Button::new("first").on_press(|| {}))
                .child(Button::new("second").on_press(|| {})),
        );
        let out = walk(&core);
        // Three layout entries: the two buttons plus the `flex` row `View`
        // itself (pushed last — `render_view` records its own rect after
        // recursing into its children).
        assert_eq!(out.layouts.len(), 3);
        let first = out.layouts[0].rect;
        let second = out.layouts[1].rect;
        assert_eq!(
            first.origin.y, second.origin.y,
            "flex row children must share the same y, not stack vertically"
        );
        assert!(
            second.origin.x >= first.width_end(),
            "the second button must sit to the right of (or exactly abutting) the first"
        );
    }

    #[test]
    fn button_node_emits_quad_text_and_hit_entry() {
        let core = CoreMikui::new().child(
            Button::new("Ok")
                .variant(ButtonVariant::Primary)
                .on_press(|| {}),
        );
        let out = walk(&core);

        let quads = out
            .scene
            .primitives
            .iter()
            .filter(|p| matches!(p, Primitive::Quad(_)))
            .count();
        let texts = out
            .scene
            .primitives
            .iter()
            .filter(|p| matches!(p, Primitive::Text(_)))
            .count();
        assert!(quads >= 1, "button must paint a quad");
        assert_eq!(texts, 1, "button must paint a single label");
        assert!(
            !out.hit_tests.is_empty(),
            "button must register at least one hit entry"
        );
        assert!(
            out.hit_tests.iter().all(|h| h.action.is_some()),
            "action must propagate to every hit entry registered for the button"
        );
    }

    #[test]
    fn adornment_only_button_matches_the_explicit_default_recipe() {
        use mikui_runtime::{ButtonIconPosition, ButtonSize};

        let adorned = || {
            Button::new("Delete")
                .variant(ButtonVariant::Destructive)
                .icon(
                    ButtonIconPosition::Start,
                    mikui_runtime::status_document(false),
                )
                .on_press(|| {})
        };

        let implicit = CoreMikui::new().child(adorned());
        let implicit_output = walk(&implicit);
        let explicit_output = walk(&CoreMikui::new().child(adorned().size(ButtonSize::Default)));
        assert_eq!(
            implicit_output.layouts[0].rect,
            explicit_output.layouts[0].rect
        );
        assert_eq!(
            implicit_output.scene.primitives,
            explicit_output.scene.primitives
        );

        let pointer_center = |output: &WalkOutput| {
            let rect = output.layouts[0].rect;
            Point::new(
                rect.origin.x + rect.size.width / 2.0,
                rect.origin.y + rect.size.height / 2.0,
            )
        };
        assert_eq!(
            pointer::cursor_for_hit(
                implicit.tree(),
                &implicit_output.hit_tests,
                pointer_center(&implicit_output),
            ),
            pointer::PointerCursor::Default,
        );

        let legacy = CoreMikui::new().child(Button::new("Delete").on_press(|| {}));
        let legacy_output = walk(&legacy);
        assert_eq!(legacy_output.layouts[0].rect.size.height, BUTTON_HEIGHT_PX);
        assert_eq!(
            pointer::cursor_for_hit(
                legacy.tree(),
                &legacy_output.hit_tests,
                pointer_center(&legacy_output),
            ),
            pointer::PointerCursor::Pointer,
        );
    }

    /// #311 review follow-up regression. Before this fix,
    /// `WgpuLeafMeasure::measure_text_inner` hardcoded `FontId::BITMAP` in
    /// its `LayoutSpec` regardless of which font `Renderer::set_slug_font`
    /// actually selected for painting — so a `Button` label measured its
    /// reserved width against bitmap's fixed 5×7 glyph cells while Slug
    /// (Abel, a proportional face with different glyph widths) drew into
    /// that same rect. Reported repro: `Button::new("WWWWWWWWWW")` in an
    /// 800px viewport measured at bitmap's narrower width, then the text
    /// system's own `max_width_px` ellipsis path (#182) kicked in against
    /// that too-narrow rect, rendering `"WWWWWWW…"` instead of the full
    /// label — a visible truncation even though every glyph itself
    /// extracted fine. This both proves measurement now changes when a
    /// Slug font is selected, and that the full label survives end to end
    /// through the exact `expand_slug_text` seam `Renderer::render` drives.
    #[cfg(all(not(target_arch = "wasm32"), feature = "slug"))]
    #[test]
    fn button_measurement_honors_the_selected_slug_font_not_bitmap_metrics() {
        use mikui_text::CompositeTextSystem;
        use mikui_vector::{SlugBlobCache, SlugConfig};

        // Abel (Google Fonts, SIL Open Font License 1.1) — test-only
        // fixture, never bundled into this crate's shipped (non-test) code.
        const ABEL: &[u8] = include_bytes!("../../text/tests/fixtures/abel/Abel-Regular.ttf");

        let mut text_system = CompositeTextSystem::new();
        let font_id = text_system
            .register_sfnt_face(std::sync::Arc::from(ABEL.to_vec().into_boxed_slice()), 0)
            .expect("Abel registers");

        let label = "WWWWWWWWWW";
        let core = CoreMikui::new().child(Button::new(label).variant(ButtonVariant::Primary));
        let registry = WgpuRendererRegistry::with_defaults();

        let bitmap_options = WalkOptions {
            viewport: Size::new(800.0, 600.0),
            theme: WgpuTheme::default(),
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
        let bitmap_out =
            walk_app_tree(core.tree(), &registry, &bitmap_options).expect("walk (bitmap)");
        let bitmap_width = text_primitives(&bitmap_out.scene)[0].rect.size.width;

        let slug_options = WalkOptions {
            viewport: Size::new(800.0, 600.0),
            theme: WgpuTheme::default(),
            text_system: &text_system,
            slug_font_id: Some(font_id),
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
        let slug_out = walk_app_tree(core.tree(), &registry, &slug_options).expect("walk (slug)");
        let slug_width = text_primitives(&slug_out.scene)[0].rect.size.width;

        assert!(
            (slug_width - bitmap_width).abs() > 1.0,
            "the walker's measured button-label width must change once a \
             Slug font is selected (bitmap={bitmap_width}, slug={slug_width}) \
             — an unchanged width means measurement is still ignoring \
             `slug_font_id` and ignoring it is exactly the bug this test \
             guards against"
        );

        let mut cache = SlugBlobCache::new(SlugConfig::new(16, 16, 1));
        let expanded = crate::slug_text::expand_slug_text(
            &slug_out.scene.primitives,
            Some(font_id),
            None,
            None,
            HintingMode::None,
            1.0,
            &text_system,
            &mut cache,
        );
        let slug_glyphs = expanded
            .iter()
            .filter(|p| matches!(p, Primitive::SlugGlyph(_)))
            .count();
        assert_eq!(
            slug_glyphs,
            label.chars().count(),
            "every character of the button label must survive as a Slug \
             glyph — fewer means the walker's rect (measured against \
             `slug_font_id`) was still too narrow for Abel's real glyph \
             widths and the label got ellipsized/truncated"
        );
    }

    /// #441 review follow-up: reproduces the reviewer's exact repro — a
    /// *bold-only* configuration (`slug_font_id_bold` registered,
    /// `slug_font_id` itself `None`, i.e. no regular face at all). Before
    /// this fix, `EmbeddedRenderer::render_into` gated its whole
    /// `expand_slug_text` call on `self.slug_font_id.map(..)`, so a
    /// bold-only config always fell through to `scene.primitives`
    /// unexpanded — painted as bitmap text — while `measure_text_inner`
    /// had already reserved layout space against the *Slug* metrics of
    /// the bold face via `slug_font_id_bold.or(slug_font_id)`. Bitmap and
    /// Slug glyph metrics diverge, so the reserved box could be too narrow
    /// for what actually painted — truncation, not just a cosmetic
    /// mismatch.
    ///
    /// Drives `WgpuLeafMeasure` directly (same pattern as the test above)
    /// rather than a full `walk_app_tree`, since a block `Text` node's
    /// rect normally stretches to its container's width regardless of
    /// font — `measure_text_inner`'s own *natural* (unconstrained,
    /// `max_width_px: None`) width is what actually differs between
    /// bitmap and Slug metrics, and what a non-stretched caller (e.g. a
    /// Row's content-driven sizing pass) would reserve.
    ///
    /// Asserts both halves of the fix: (1) the bold face's natural Slug
    /// width differs from the bitmap width, and (2) `expand_slug_text` —
    /// called exactly as `EmbeddedRenderer` now calls it, with
    /// `slug_font_id: None` — fully converts the bold-weight text to Slug
    /// glyphs inside a box sized to that Slug width, with no
    /// leftover/truncated bitmap text.
    #[cfg(all(not(target_arch = "wasm32"), feature = "slug"))]
    #[test]
    fn bold_only_config_with_no_regular_face_measures_and_paints_consistently() {
        use mikui_runtime::style::ResolvedStyle;
        use mikui_text::CompositeTextSystem;
        use mikui_vector::{SlugBlobCache, SlugConfig};

        // Abel (Google Fonts, SIL Open Font License 1.1) — test-only
        // fixture, never bundled into this crate's shipped (non-test) code.
        const ABEL: &[u8] = include_bytes!("../../text/tests/fixtures/abel/Abel-Regular.ttf");

        let mut text_system = CompositeTextSystem::new();
        let bold_font_id = text_system
            .register_sfnt_face(std::sync::Arc::from(ABEL.to_vec().into_boxed_slice()), 0)
            .expect("Abel registers");
        let theme = WgpuTheme::default();
        let bold_style = ResolvedStyle {
            font_bold: true,
            ..ResolvedStyle::default()
        };
        let title = "WWWWWWWWWW";

        let bitmap_measure = WgpuLeafMeasure {
            theme: &theme,
            text_system: &text_system,
            slug_font_id: None,
            slug_font_id_bold: None,
            slug_font_id_medium: None,
            viewport_width: 1024.0,
        };
        let bitmap_width = bitmap_measure
            .measure_text(title, TextVariant::Heading2, &bold_style, None)
            .size
            .width;

        // Bold-only: `slug_font_id` (regular) is `None`, only
        // `slug_font_id_bold` is registered.
        let bold_only_measure = WgpuLeafMeasure {
            theme: &theme,
            text_system: &text_system,
            slug_font_id: None,
            slug_font_id_bold: Some(bold_font_id),
            slug_font_id_medium: None,
            viewport_width: 1024.0,
        };
        let bold_only_width = bold_only_measure
            .measure_text(title, TextVariant::Heading2, &bold_style, None)
            .size
            .width;

        assert!(
            (bold_only_width - bitmap_width).abs() > 1.0,
            "measurement must change once a bold Slug font is registered, \
             even with no regular face at all (bitmap={bitmap_width}, \
             bold-only={bold_only_width})"
        );

        // The box `measure_text_inner` would actually reserve for this
        // text in a bold-only config — exactly `bold_only_width` wide, no
        // slack. If paint falls back to the (wider) bitmap lane, the
        // wider-than-reserved text must get truncated/bailed to a narrowed
        // primitive below.
        let primitive = Primitive::Text(PrimitiveText {
            rect: crate::types::Rect::new(
                crate::types::Point::new(0.0, 0.0),
                Size::new(bold_only_width, 24.0),
            ),
            content: title.to_string(),
            style: crate::types::TextStyle {
                font: crate::types::FontFaceId(0),
                font_size_px: 18.0,
                line_height_px: 22.5,
                color: crate::types::Color::rgb(1.0, 1.0, 1.0),
                align: crate::types::TextAlign::Start,
                weight: FontWeight::Bold,
            },
        });

        // Mirror exactly what `EmbeddedRenderer::render_into` now does:
        // call `expand_slug_text` with `slug_font_id: None` alongside the
        // registered bold face.
        let mut cache = SlugBlobCache::new(SlugConfig::new(16, 16, 1));
        let expanded = crate::slug_text::expand_slug_text(
            &[primitive],
            None,
            Some(bold_font_id),
            None,
            HintingMode::None,
            1.0,
            &text_system,
            &mut cache,
        );
        let slug_glyphs = expanded
            .iter()
            .filter(|p| matches!(p, Primitive::SlugGlyph(_)))
            .count();
        let leftover_bitmap_text = expanded
            .iter()
            .any(|p| matches!(p, Primitive::Text(t) if t.content == title));
        assert_eq!(
            slug_glyphs,
            title.chars().count(),
            "every character of the bold-weight title must survive as a \
             Slug glyph in a bold-only config, inside the exact box \
             measurement reserved — fewer means the paint path fell back \
             to bitmap despite measurement reserving space against the \
             bold face's Slug metrics, exactly the truncation bug this \
             test guards against"
        );
        assert!(
            !leftover_bitmap_text,
            "the title must not survive as an unexpanded bitmap `Text` \
             primitive once a bold face is registered, even with no \
             regular face configured"
        );
    }

    /// #580: `ToggleRenderer::render` paints a non-empty `label` to the
    /// right of the track (`components::toggle_with_label`) — this
    /// measurer must reserve width for it too, or a sibling laid out
    /// after the toggle in a row would overlap the label `render` paints.
    #[test]
    fn measure_custom_widens_a_toggle_with_a_label() {
        use mikui_runtime::style::ResolvedStyle;

        let theme = WgpuTheme::default();
        let text_system = BitmapTextSystem::new();
        let measure = WgpuLeafMeasure {
            theme: &theme,
            text_system: &text_system,
            slug_font_id: None,
            slug_font_id_bold: None,
            slug_font_id_medium: None,
            viewport_width: 1024.0,
        };
        let style = ResolvedStyle::default();

        let unlabeled = measure.measure_custom(
            "toggle",
            &serde_json::json!({ "checked": true }),
            &style,
            None,
        );
        let labeled = measure.measure_custom(
            "toggle",
            &serde_json::json!({ "checked": true, "label": "Airplane Mode" }),
            &style,
            None,
        );
        assert!(
            labeled.size.width > unlabeled.size.width,
            "a toggle with a label must reserve more width than one without"
        );
        assert_eq!(
            unlabeled.size.width,
            theme.toggle().width,
            "an unlabeled toggle keeps the plain track-only default width"
        );

        let empty_label = measure.measure_custom(
            "toggle",
            &serde_json::json!({ "checked": true, "label": "" }),
            &style,
            None,
        );
        assert_eq!(
            empty_label.size.width, unlabeled.size.width,
            "an empty label string must not reserve any extra width"
        );

        // An explicit `width` overrides only the *track*'s own width — a
        // label alongside it still reserves its own extra space on top,
        // the same as the unlabeled/labeled pair above, since
        // `ToggleRenderer::render`/`components::toggle_with_label` always
        // paint the label starting right after the track rect `width`
        // describes, never inside it (review finding: a prior version of
        // this measurer let `width` silently swallow the label's own
        // reservation, so a sibling laid out after this toggle overlapped
        // the label `render` still painted).
        let overridden_unlabeled = measure.measure_custom(
            "toggle",
            &serde_json::json!({ "checked": true, "width": 50.0 }),
            &style,
            None,
        );
        assert_eq!(
            overridden_unlabeled.size.width, 50.0,
            "with no label, an explicit `width` is the whole reservation"
        );
        let overridden_labeled = measure.measure_custom(
            "toggle",
            &serde_json::json!({ "checked": true, "label": "Airplane Mode", "width": 50.0 }),
            &style,
            None,
        );
        assert_eq!(
            overridden_labeled.size.width,
            50.0 + (labeled.size.width - unlabeled.size.width),
            "with a label, an explicit `width` sets only the track's own \
             width — the label still reserves the same extra width on top \
             of it that it does over the default track"
        );
    }

    /// #654: a `badge` custom node must reserve its own real content box
    /// (real-glyph-measured label width + theme padding) instead of the
    /// flat `(80, 22)` every badge used to get regardless of label
    /// length — a short label ("New") must reserve a visibly narrower box
    /// than a long one ("Destructive"), the same shape
    /// `measure_custom_widens_a_toggle_with_a_label` already proves for
    /// `"toggle"`.
    #[test]
    fn measure_custom_sizes_a_badge_to_its_own_real_label_width() {
        use mikui_runtime::style::ResolvedStyle;

        let theme = WgpuTheme::default();
        let text_system = BitmapTextSystem::new();
        let measure = WgpuLeafMeasure {
            theme: &theme,
            text_system: &text_system,
            slug_font_id: None,
            slug_font_id_bold: None,
            slug_font_id_medium: None,
            viewport_width: 1024.0,
        };
        let style = ResolvedStyle::default();

        let short = measure.measure_custom(
            "badge",
            &serde_json::json!({ "label": "New" }),
            &style,
            None,
        );
        let long = measure.measure_custom(
            "badge",
            &serde_json::json!({ "label": "Destructive" }),
            &style,
            None,
        );
        assert!(
            short.size.width < long.size.width,
            "a short label's badge ({}) must reserve a narrower box than a \
             long label's ({}) — both are flat 80px under the pre-#654 \
             fixed-box default this guards against",
            short.size.width,
            long.size.width,
        );
        assert_ne!(
            short.size.width, 80.0,
            "a short label's badge must not keep the old flat 80px default"
        );

        // `size: "sm"` resolves a visibly smaller font (10px vs. the
        // default's 13px, `WgpuTheme::badge_label_metrics`) — its box must
        // shrink to match, same label.
        let small = measure.measure_custom(
            "badge",
            &serde_json::json!({ "label": "Destructive", "size": "sm" }),
            &style,
            None,
        );
        assert!(
            small.size.width < long.size.width,
            "an sm badge must reserve a narrower box than a default-size \
             badge with the same label"
        );
        assert!(
            small.size.height < long.size.height,
            "an sm badge must reserve a shorter box than a default-size \
             badge with the same label"
        );

        // An explicit `width`/`height` prop still overrides, same
        // precedence as every other arm in `measure_custom`.
        let overridden = measure.measure_custom(
            "badge",
            &serde_json::json!({ "label": "New", "width": 120.0, "height": 30.0 }),
            &style,
            None,
        );
        assert_eq!(overridden.size.width, 120.0);
        assert_eq!(overridden.size.height, 30.0);
    }

    /// #580/#598 review follow-up: `measure_custom`'s `"toggle"` arm and
    /// `components::toggle_with_label` both used to size the label purely
    /// from `chars().count() * font_size_px * 0.6` — a flat per-glyph
    /// average that undershoots the bundled Lato font's real advance
    /// widths. "On" at 13px/0.6 reserved only 15.6px, narrower than
    /// Lato's own advance for those two glyphs, so the real tessellation
    /// pass's `max_width_px` clip (`slug_text::expand_slug_text`,
    /// constrained to the painted `Text` primitive's own rect width)
    /// ellipsized/truncated it despite the row having ample space. Drives
    /// the real `WgpuLeafMeasure`/render path end to end (not a mock
    /// measurer, and not the formula directly) with a real Lato
    /// `CompositeTextSystem` — the toggle's painted label `Text`
    /// primitive, once run through the real tessellation pipeline, must
    /// keep both of "On"'s glyphs as Slug glyphs with zero bitmap/ellipsis
    /// fallback.
    #[cfg(all(not(target_arch = "wasm32"), feature = "slug"))]
    #[test]
    fn toggle_label_survives_real_tessellation_without_ellipsis_fallback() {
        use mikui_core::components::{Mikui as CoreMikui, Toggle};
        use mikui_text::CompositeTextSystem;
        use mikui_vector::{SlugBlobCache, SlugConfig};

        const LATO: &[u8] =
            include_bytes!("../../../crates/text/tests/fixtures/lato/Lato-Regular.ttf");
        let mut text_system = CompositeTextSystem::new();
        let font_id = text_system
            .register_sfnt_face(std::sync::Arc::from(LATO.to_vec().into_boxed_slice()), 0)
            .expect("Lato registers");

        let core = CoreMikui::new().child(Toggle::new().label("On").checked(true));
        let registry = WgpuRendererRegistry::with_defaults();
        let options = WalkOptions {
            viewport: Size::new(800.0, 600.0),
            theme: WgpuTheme::default(),
            text_system: &text_system,
            slug_font_id: Some(font_id),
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
        let out = walk_app_tree(core.tree(), &registry, &options).expect("walk");

        let label = text_primitives(&out.scene)
            .into_iter()
            .find(|t| t.content == "On")
            .expect("toggle label text primitive present")
            .clone();

        let mut cache = SlugBlobCache::new(SlugConfig::new(16, 16, 1));
        let expanded = crate::slug_text::expand_slug_text(
            &[Primitive::Text(label)],
            Some(font_id),
            None,
            None,
            mikui_text::HintingMode::None,
            1.0,
            &text_system,
            &mut cache,
        );
        let slug_glyphs = expanded
            .iter()
            .filter(|p| matches!(p, Primitive::SlugGlyph(_)))
            .count();
        assert_eq!(
            slug_glyphs, 2,
            "both of \"On\"'s glyphs must survive as Slug glyphs — fewer \
             means the painted box was too narrow and the real tessellation \
             pass ellipsized/truncated it, exactly that bug"
        );
        assert!(
            !expanded
                .iter()
                .any(|p| matches!(p, Primitive::Text(t) if t.content == "On")),
            "\"On\" must not survive as an unexpanded bitmap Text primitive"
        );
    }

    /// Review finding (round 3): `components::textarea`'s own paint pass
    /// used to bound each line to a flat per-char advance-width
    /// approximation (`font_size_px * 0.5`) rather than real glyph
    /// measurement — reasonable-looking for a monospace guess, but a
    /// real proportional font's wide glyphs advance well past that
    /// guess, so the painted `line_rect` ended up narrower than the
    /// real glyph run, and the real tessellation pass's own
    /// `max_width_px`-gated ellipsis synthesis (`slug_text::
    /// expand_slug_text`, same mechanism `toggle_label_survives_real_
    /// tessellation_without_ellipsis_fallback` above exercises)
    /// truncated the line — the review's own repro: 100 `W`s (the
    /// bundled Lato font's widest common glyph) in a default-width box
    /// still ended in an ellipsis with the caret at the end. Drives the
    /// real `WgpuLeafMeasure`/render path end to end with a real Lato
    /// `CompositeTextSystem`, the same way the toggle test above does —
    /// every one of the 100 `W` glyphs must survive as a real Slug
    /// glyph, zero truncated into an ellipsis.
    #[cfg(all(not(target_arch = "wasm32"), feature = "slug"))]
    #[test]
    fn textarea_line_survives_real_tessellation_without_ellipsis_fallback() {
        use mikui_core::components::{Mikui as CoreMikui, Textarea};
        use mikui_text::CompositeTextSystem;
        use mikui_vector::{SlugBlobCache, SlugConfig};

        const LATO: &[u8] =
            include_bytes!("../../../crates/text/tests/fixtures/lato/Lato-Regular.ttf");
        let mut text_system = CompositeTextSystem::new();
        let font_id = text_system
            .register_sfnt_face(std::sync::Arc::from(LATO.to_vec().into_boxed_slice()), 0)
            .expect("Lato registers");

        let value = "W".repeat(100);
        let core = CoreMikui::new().child(Textarea::new(value.clone()));
        let registry = WgpuRendererRegistry::with_defaults();
        let options = WalkOptions {
            viewport: Size::new(800.0, 600.0),
            theme: WgpuTheme::default(),
            text_system: &text_system,
            slug_font_id: Some(font_id),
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
        let out = walk_app_tree(core.tree(), &registry, &options).expect("walk");

        let line = text_primitives(&out.scene)
            .into_iter()
            .find(|t| t.content == value)
            .expect("textarea line text primitive present")
            .clone();

        let mut cache = SlugBlobCache::new(SlugConfig::new(16, 16, 1));
        let expanded = crate::slug_text::expand_slug_text(
            &[Primitive::Text(line)],
            Some(font_id),
            None,
            None,
            mikui_text::HintingMode::None,
            1.0,
            &text_system,
            &mut cache,
        );
        let slug_glyphs = expanded
            .iter()
            .filter(|p| matches!(p, Primitive::SlugGlyph(_)))
            .count();
        assert_eq!(
            slug_glyphs, 100,
            "all 100 \"W\" glyphs must survive as Slug glyphs — fewer \
             means the painted line was too narrow and the real \
             tessellation pass ellipsized/truncated it, exactly that bug"
        );
        assert!(
            !expanded
                .iter()
                .any(|p| matches!(p, Primitive::Text(t) if t.content == value)),
            "the line must not survive as an unexpanded bitmap Text \
             primitive"
        );
    }

    /// Review finding reproduction: a real `flex` row walk (not just the
    /// measurer in isolation, like the test above) with an explicit
    /// `width: 44.0` *and* a long label on the first toggle — before the
    /// fix, `measure_custom`'s generic `width` override replaced the whole
    /// reservation with the bare 44px track, so the second toggle's hit
    /// rect started at x=44 while the first toggle's own label (painted by
    /// `render`, which always treats `width` as track-only) still
    /// physically extended well past that — the exact "next toggle at
    /// x=44 while the first label still occupied x=50-151.4" overlap the
    /// finding reported.
    #[test]
    fn an_explicit_width_on_a_labeled_toggle_does_not_let_the_next_sibling_overlap_its_label() {
        // No cross-platform builder method sets `width` (#580 shipped no
        // such knob) — both nodes are pushed directly to reach the same
        // raw-prop shape the finding's own repro used, the same way
        // `non_overlay_badge_still_participates_in_normal_flow` above
        // reaches `badge`'s own `height` prop.
        let mut core = CoreMikui::new();
        let root = core.tree().root();
        let row = core.tree_mut().push_view(root, "flex gap-0").expect("row");
        core.tree_mut()
            .push_custom(
                row,
                "toggle",
                serde_json::json!({ "checked": true, "label": "Airplane mode", "width": 44.0 }),
                "",
            )
            .expect("first toggle");
        core.tree_mut()
            .push_custom(row, "toggle", serde_json::json!({ "checked": false }), "")
            .expect("second toggle");

        let out = walk(&core);
        // `NodeKind::Custom` records no `out.layouts` entry of its own
        // (only `render_custom_node`'s painted primitives/hit entries), and
        // `out.hit_tests`'s rects are `render`'s own `hit_padding`-expanded
        // silhouettes, not the plain measured box — adjacent hit zones are
        // meant to interlock a little, so comparing those would report an
        // overlap even for two perfectly-placed toggles. Read the actual
        // painted geometry instead: the first toggle's label text (it has
        // the only one in this tree) versus the second toggle's track.
        let label_right_edge = text_primitives(&out.scene)
            .iter()
            .find(|t| t.content == "Airplane mode")
            .expect("first toggle's label text primitive")
            .rect
            .width_end();
        let track_fill = WgpuTheme::default().toggle().off_fill;
        let second_toggle_left_edge = out
            .scene
            .primitives
            .iter()
            .filter_map(|p| toggle_track_x(p, track_fill))
            .filter(|&x| x >= 44.0 - 0.01)
            .reduce(f32::min)
            .expect("second toggle track");
        assert!(
            second_toggle_left_edge >= label_right_edge - 0.01,
            "the second toggle's track (left edge {second_toggle_left_edge}) \
             must not start before the first toggle's label text ends \
             (right edge {label_right_edge}) — starting earlier means the \
             first toggle's reserved width (track + label) didn't actually \
             cover where its label gets painted, so the second toggle \
             overlaps it"
        );
    }

    /// #580/#598 review follow-up: the same sibling-overlap invariant
    /// [`an_explicit_width_on_a_labeled_toggle_does_not_let_the_next_sibling_overlap_its_label`]
    /// checks for `Toggle`'s own `width` prop, but for a `Slider`'s
    /// `w-*` class — proving the fix lives in the actual layout
    /// reservation (`measure_custom`'s `"slider"` arm), not just in what
    /// `SliderRenderer` happens to paint for itself. A paint-only fix
    /// would still report the slider's own `value_rect` as 320px wide
    /// while leaving every *other* node in the row sized against the
    /// old, un-widened 200px reservation.
    #[test]
    fn a_width_class_on_a_slider_reserves_room_for_the_next_sibling() {
        use mikui_core::components::{Mikui as CoreMikui, Slider, Toggle, View};

        let core = CoreMikui::new().child(
            View::new()
                .class("flex gap-0")
                .child(Slider::new().min(0.0).max(10.0).value(5.0).class("w-80"))
                .child(Toggle::new()),
        );

        let out = walk(&core);
        let slider_hit = out
            .hit_tests
            .first()
            .expect("the slider must produce a hit-test entry");
        let slider_track_right_edge = slider_hit.rect.width_end();
        assert_eq!(
            slider_track_right_edge, 320.0,
            "a `w-80` class must resolve to the real 320px-wide allocated \
             track, not the hardcoded 200px SLIDER_WIDTH_PX default"
        );
        let track_fill = WgpuTheme::default().toggle().off_fill;
        let toggle_track_left_edge = out
            .scene
            .primitives
            .iter()
            .filter_map(|p| toggle_track_x(p, track_fill))
            .filter(|&x| x >= slider_track_right_edge - 10.0)
            .reduce(f32::min)
            .expect("toggle track at slider edge");

        // Tight equality, not `>=`: with `gap-0` and no padding, the
        // toggle's own track must start *exactly* at the slider's right
        // edge.
        assert!(
            (toggle_track_left_edge - slider_track_right_edge).abs() < 0.5,
            "the toggle sibling's track (left edge {toggle_track_left_edge}) \
             must start exactly at the slider's own `w-80`-resolved track \
             right edge ({slider_track_right_edge}) — a mismatch means the \
             row's layout reservation for the slider was never actually \
             widened to 320px, even if the slider's own painted track was"
        );
    }

    /// #580/#598: `bridge::builtins::SegmentedSelectRenderer`'s default
    /// width is `options.len() * SEGMENTED_SELECT_SEGMENT_WIDTH_PX` — not
    /// an approximation like the toggle label case above, since every
    /// segment is drawn into a fixed-size slot `render` itself also
    /// controls. This measurer must reserve exactly that, or a sibling
    /// laid out after the control would overlap the later segments.
    #[test]
    fn measure_custom_sizes_a_segmented_select_by_its_option_count() {
        use mikui_runtime::style::ResolvedStyle;

        let theme = WgpuTheme::default();
        let text_system = BitmapTextSystem::new();
        let measure = WgpuLeafMeasure {
            theme: &theme,
            text_system: &text_system,
            slug_font_id: None,
            slug_font_id_bold: None,
            slug_font_id_medium: None,
            viewport_width: 1024.0,
        };
        let style = ResolvedStyle::default();

        let three_options = measure.measure_custom(
            "segmented_select",
            &serde_json::json!({ "options": ["A", "B", "C"], "selected": 0 }),
            &style,
            None,
        );
        assert_eq!(
            three_options.size.width,
            3.0 * crate::components::SEGMENTED_SELECT_SEGMENT_WIDTH_PX
        );
        assert_eq!(
            three_options.size.height,
            crate::components::SEGMENTED_SELECT_HEIGHT_PX
        );

        let zero_options =
            measure.measure_custom("segmented_select", &serde_json::json!({}), &style, None);
        assert_eq!(
            zero_options.size.width,
            crate::components::SEGMENTED_SELECT_SEGMENT_WIDTH_PX,
            "a missing/empty `options` array must still reserve at least one segment's width"
        );

        let overridden = measure.measure_custom(
            "segmented_select",
            &serde_json::json!({ "options": ["A", "B"], "width": 300.0 }),
            &style,
            None,
        );
        assert_eq!(overridden.size.width, 300.0, "an explicit width still wins");
    }

    /// #581: `bridge::builtins::TabsRenderer` reuses `segmented_select`'s
    /// own default sizing exactly (see that renderer's own doc for the
    /// equal-width-segment simplification) — mirroring
    /// `measure_custom_sizes_a_segmented_select_by_its_option_count`
    /// above, reading `"labels"` instead of `"options"`.
    #[test]
    fn measure_custom_sizes_tabs_by_its_label_count() {
        use mikui_runtime::style::ResolvedStyle;

        let theme = WgpuTheme::default();
        let text_system = BitmapTextSystem::new();
        let measure = WgpuLeafMeasure {
            theme: &theme,
            text_system: &text_system,
            slug_font_id: None,
            slug_font_id_bold: None,
            slug_font_id_medium: None,
            viewport_width: 1024.0,
        };
        let style = ResolvedStyle::default();

        let three_tabs = measure.measure_custom(
            "tabs",
            &serde_json::json!({ "labels": ["Account", "Password", "Billing"], "selected": 0 }),
            &style,
            None,
        );
        assert_eq!(
            three_tabs.size.width,
            3.0 * crate::components::SEGMENTED_SELECT_SEGMENT_WIDTH_PX
        );
        assert_eq!(
            three_tabs.size.height,
            crate::components::SEGMENTED_SELECT_HEIGHT_PX
        );

        let zero_tabs = measure.measure_custom("tabs", &serde_json::json!({}), &style, None);
        assert_eq!(
            zero_tabs.size.width,
            crate::components::SEGMENTED_SELECT_SEGMENT_WIDTH_PX,
            "a missing/empty `labels` array must still reserve at least one tab's width"
        );
    }

    /// Review follow-up (round 3): if a `"tabs"` node's own `style` ever
    /// does carry an explicit `w-*`/`h-*` (it doesn't via the public
    /// `Tabs::class` API — see `components::tabs::lower_to_tree`'s own
    /// doc for why that targets the wrapper `View`, not this bar node —
    /// but `measure_custom` has no way to know that from here, and a
    /// future caller could still push a raw `"tabs"` Custom node with its
    /// own class, the same way this crate's own tests do for other kinds
    /// elsewhere), it must win over the label-count-derived default,
    /// matching `TabsRenderer::render`'s own `ctx.resolved_size` fix.
    #[test]
    fn measure_custom_honors_an_explicit_width_and_height_on_a_tabs_node() {
        use mikui_runtime::style::ResolvedStyle;

        let theme = WgpuTheme::default();
        let text_system = BitmapTextSystem::new();
        let measure = WgpuLeafMeasure {
            theme: &theme,
            text_system: &text_system,
            slug_font_id: None,
            slug_font_id_bold: None,
            slug_font_id_medium: None,
            viewport_width: 1024.0,
        };
        let style = ResolvedStyle {
            width: Some(96),
            height: Some(16),
            ..ResolvedStyle::default()
        };

        let sized = measure.measure_custom(
            "tabs",
            &serde_json::json!({ "labels": ["Account", "Password"], "selected": 0 }),
            &style,
            None,
        );
        assert_eq!(sized.size.width, 384.0);
        assert_eq!(
            sized.size.height, 64.0,
            "an explicit `w-96 h-16` must resolve to 384×64, not the \
             label-count-derived segmented-select default"
        );
    }

    #[test]
    fn measure_custom_reserves_option_rows_for_an_open_select_but_not_a_closed_one() {
        use mikui_runtime::style::ResolvedStyle;

        let theme = WgpuTheme::default();
        let text_system = BitmapTextSystem::new();
        let measure = WgpuLeafMeasure {
            theme: &theme,
            text_system: &text_system,
            slug_font_id: None,
            slug_font_id_bold: None,
            slug_font_id_medium: None,
            viewport_width: 1024.0,
        };
        let style = ResolvedStyle::default();

        let closed = measure.measure_custom(
            "select",
            &serde_json::json!({ "options": ["A", "B", "C"], "open": false }),
            &style,
            None,
        );
        assert_eq!(
            closed.size.height,
            crate::components::SELECT_TRIGGER_HEIGHT_PX,
            "a closed select reserves only the trigger's own height"
        );

        let open = measure.measure_custom(
            "select",
            &serde_json::json!({ "options": ["A", "B", "C"], "open": true }),
            &style,
            None,
        );
        assert_eq!(
            open.size.height,
            crate::components::SELECT_TRIGGER_HEIGHT_PX
                + 3.0 * crate::components::SELECT_OPTION_ROW_HEIGHT_PX,
            "an open select pushes later siblings down by one row per option"
        );
        assert_eq!(open.size.width, closed.size.width);
    }

    /// #311 review follow-up (second gap). `measure_text_inner` reduced a
    /// `Text`/`LayoutSpec` layout's `Vec<LayoutRun>` with two assumptions
    /// that both broke once a single visual line could be split into
    /// multiple runs: `natural_width` took a flat max over
    /// `glyph.x_px + glyph.x_advance_px` across *every* run, ignoring each
    /// run's own `origin_x_px` (`LayoutGlyph::x_px` is run-relative —
    /// "absolute x within the parent run = pen − run origin", per
    /// `push_line_runs`), so a later run's glyphs measured as if that run
    /// started at x=0; and `height` was `line_height * runs.len()`, treating
    /// every run as its own line.
    ///
    /// A line splits into multiple runs whenever a Slug-mapped run and a
    /// bitmap-fallback run alternate within it — e.g. around a character the
    /// Slug face has no outline for, like an emoji — all sharing one
    /// `line_y_baseline_px` (the SFNT provider stamps it per *line*, not per
    /// run). Reviewer-reported repro: Abel at 16px, `"WWWWWWWWWW🙂WWWWWWWWWW"`
    /// produces 3 runs (Slug / bitmap-fallback / Slug) on exactly 1 line.
    /// Verified empirically against both the pre-fix and post-fix code
    /// during review: pre-fix measured 120.46875×60px (3 runs read as 3
    /// stacked lines, and only the narrowest run's own glyph extent counted
    /// as the width); post-fix measures 252.5375×20px (1 real line, full
    /// width across all 3 runs' combined extent).
    #[cfg(feature = "slug")]
    #[test]
    fn measurement_combines_a_mixed_slug_bitmap_line_into_one_line_not_n_runs() {
        use mikui_runtime::style::ResolvedStyle;
        use mikui_text::CompositeTextSystem;

        // Abel (Google Fonts, SIL Open Font License 1.1) — test-only
        // fixture, never bundled into this crate's shipped (non-test) code.
        const ABEL: &[u8] = include_bytes!("../../text/tests/fixtures/abel/Abel-Regular.ttf");

        let mut text_system = CompositeTextSystem::new();
        let font_id = text_system
            .register_sfnt_face(std::sync::Arc::from(ABEL.to_vec().into_boxed_slice()), 0)
            .expect("Abel registers");
        let theme = WgpuTheme::default();
        let measure = WgpuLeafMeasure {
            theme: &theme,
            text_system: &text_system,
            slug_font_id: Some(font_id),
            slug_font_id_bold: None,
            slug_font_id_medium: None,
            viewport_width: 1024.0,
        };

        // U+1F642 (🙂) has no Slug outline in Abel, so it falls back to the
        // bitmap lane mid-line, splitting this one line into 3 runs:
        // Slug "WWWWWWWWWW" / bitmap "🙂" / Slug "WWWWWWWWWW".
        let content = "WWWWWWWWWW\u{1F642}WWWWWWWWWW";
        let measured =
            measure.measure_text(content, TextVariant::Body, &ResolvedStyle::default(), None);

        assert!(
            (measured.size.height - 24.0).abs() < 0.01,
            "a single visual line split into multiple runs (one per \
             Slug/bitmap-fallback segment) must measure as exactly ONE \
             24px line at 16px body text, not `line_height * run_count` \
             (3 runs would wrongly read as 72px / 3 lines) — got height={}",
            measured.size.height
        );
        assert!(
            (200.0..280.0).contains(&measured.size.width),
            "the line's real combined width across all 3 runs (~252.5px: \
             20 W's plus the emoji) must be reported, not just the \
             narrowest run's own glyph extent (the pre-fix bug measured \
             ~120px, undercounting by ignoring later runs' \
             `origin_x_px`) — got width={}",
            measured.size.width
        );
    }

    /// Bounding box of every hit entry sharing `node` — the union of the
    /// exact-silhouette entry plus any touch-target padding strips (#186).
    fn hit_bounds_for(hit_tests: &[HitTestEntry], node: NodeId) -> Rect {
        let mut entries = hit_tests.iter().filter(|h| h.node == node);
        let first = entries
            .next()
            .expect("at least one hit entry for node")
            .rect;
        entries.fold(first, |acc, h| {
            let min_x = acc.origin.x.min(h.rect.origin.x);
            let min_y = acc.origin.y.min(h.rect.origin.y);
            let max_x = acc.width_end().max(h.rect.width_end());
            let max_y = acc.height_end().max(h.rect.height_end());
            Rect::new(
                Point::new(min_x, min_y),
                Size::new(max_x - min_x, max_y - min_y),
            )
        })
    }

    /// Acceptance (#186): `BUTTON_HEIGHT_PX` (36px) is under the 44px touch
    /// target floor. The union of the button's hit entries must meet the
    /// floor even though the painted layout rect doesn't; the unchanged
    /// painted rect's own entry is still exactly `rect` (see the dedicated
    /// corner-exclusion regression test below for why).
    #[test]
    fn button_hit_entries_union_meets_the_minimum_touch_target() {
        let core = CoreMikui::new().child(
            Button::new("Ok")
                .variant(ButtonVariant::Primary)
                .on_press(|| {}),
        );
        let out = walk(&core);
        let node = out.layouts[0].node;

        assert_eq!(out.layouts[0].rect.size.height, BUTTON_HEIGHT_PX);

        let bounds = hit_bounds_for(&out.hit_tests, node);
        assert!(bounds.size.height >= MIN_TOUCH_TARGET_PX);
        assert!(bounds.size.width >= MIN_TOUCH_TARGET_PX);

        let layout_rect = out.layouts[0].rect;
        let layout_center_y = layout_rect.origin.y + layout_rect.size.height * 0.5;
        let bounds_center_y = bounds.origin.y + bounds.size.height * 0.5;
        assert!(
            (layout_center_y - bounds_center_y).abs() < 1e-4,
            "the widened hit-entry union must stay centered on the painted button"
        );
    }

    /// A grouped action keeps vertical touch-target growth up to the 36px
    /// editor row, but never grows sideways into the editor or add-ons.
    #[test]
    fn grouped_action_grows_its_hit_target_vertically_only() {
        use mikui_core::components::{InputGroup, InputGroupAlign::InlineEnd, TextField};
        let core = CoreMikui::new().child(
            InputGroup::new(TextField::new("").placeholder("Name"))
                .addon(InlineEnd, ".dev")
                .action(
                    InlineEnd,
                    Button::new("Go")
                        .variant(ButtonVariant::Ghost)
                        .on_press(|| {}),
                ),
        );
        let out = walk(&core);
        let button = out
            .layouts
            .iter()
            .find(|l| {
                matches!(
                    core.tree().get(l.node).map(|n| &n.kind),
                    Some(mikui_runtime::NodeKind::Button(_))
                )
            })
            .expect("grouped button laid out");
        let bounds = hit_bounds_for(&out.hit_tests, button.node);
        assert_eq!(button.rect.size.height, 24.0);
        assert!(bounds.size.height >= 36.0 - 0.1, "row-high target");
        assert!((bounds.origin.x - button.rect.origin.x).abs() < 1e-3);
        assert!((bounds.size.width - button.rect.size.width).abs() < 1e-3);
    }

    #[test]
    fn nova_input_group_centres_its_text_and_rounds_more() {
        use mikui_core::components::{InputGroup, InputGroupAlign::InlineEnd, TextField};
        // (nova, height, padding at the edge, beside the button, radius)
        for (nova, height, edge, beside, radius) in
            [(false, 36.0, 12.0, 8.0, 8.0), (true, 32.0, 10.0, 6.0, 10.0)]
        {
            for (rtl, rounded) in [(false, false), (true, false), (false, true)] {
                let group = InputGroup::new(TextField::new("").placeholder("Name"))
                    .action(InlineEnd, Button::new("Go").on_press(|| {}))
                    .rounded(rounded);
                let group = if nova { group.nova() } else { group };
                let mut core = CoreMikui::new().child(group);
                let tree = core.tree_mut();
                let group = tree.get(tree.root()).unwrap().children[0];
                if rtl {
                    tree.set_direction(group, Some(mikui_runtime::Direction::Rtl));
                }
                let editor =
                    mikui_core::components::input_group::editor_id(tree, tree.get(group).unwrap())
                        .unwrap();
                let out = walk(&core);
                let rect = |id| out.layouts.iter().find(|l| l.node == id).unwrap().rect;
                let (frame, field) = (rect(group), rect(editor));
                let case = format!("nova={nova} rtl={rtl} rounded={rounded}");
                assert_eq!(frame.size.height, height, "{case}");
                let text = out
                    .scene
                    .primitives
                    .iter()
                    .find_map(|primitive| match primitive {
                        Primitive::Text(text) if text.content == "Name" => Some(text.rect),
                        _ => None,
                    })
                    .expect("placeholder");
                let left = if rtl { beside } else { edge };
                assert_eq!(text.origin.x - field.origin.x, left, "{case}");
                assert_eq!(text.size.width, field.size.width - edge - beside, "{case}");
                assert_eq!(text.size.height, 20.0, "{case}");
                assert_eq!(
                    text.origin.y - frame.origin.y,
                    (height - 20.0) / 2.0,
                    "{case}"
                );
                let radius = if rounded { height / 2.0 } else { radius };
                assert!(
                    out.scene.primitives.iter().any(|primitive| matches!(
                        primitive,
                        Primitive::Quad(quad)
                            if quad.rect == frame && quad.corner_radii == CornerRadii::all(radius)
                    )),
                    "{case}: group radius"
                );
            }
        }
    }

    /// The row-high action target must never reach into the next group: with
    /// a short (`h-8`) textarea row the strip is clipped to the row, and the
    /// real hit winner above the row is the neighbour, in both directions.
    #[test]
    fn grouped_action_hit_winner_stays_inside_its_row_in_both_directions() {
        use mikui_core::components::{
            InputGroup, InputGroupAlign::InlineEnd, TextField, Textarea, View,
        };
        use mikui_core::layout::Direction;
        for rtl in [false, true] {
            let mut root = View::new().class("flex flex-col");
            if rtl {
                root = root.direction(Direction::Rtl);
            }
            let core = CoreMikui::new().child(
                root.child(InputGroup::new(TextField::new("").placeholder("above")))
                    .child(
                        InputGroup::textarea(Textarea::new("").class("h-8")).action(
                            InlineEnd,
                            Button::new("Go")
                                .variant(ButtonVariant::Ghost)
                                .on_press(|| {}),
                        ),
                    ),
            );
            let out = walk(&core);
            let tree = core.tree();
            let button = out
                .layouts
                .iter()
                .find(|l| {
                    matches!(
                        tree.get(l.node).map(|n| &n.kind),
                        Some(mikui_runtime::NodeKind::Button(_))
                    )
                })
                .expect("button laid out");
            let row_id = tree.get(button.node).and_then(|n| n.parent).unwrap();
            let row = out.layouts.iter().find(|l| l.node == row_id).unwrap().rect;
            let x = button.rect.origin.x + button.rect.size.width / 2.0;
            let winner = |y: f32| {
                crate::pointer::hit_entry(&out.hit_tests, Point::new(x, y)).map(|h| h.node)
            };
            assert_eq!(winner(button.rect.origin.y + 1.0), Some(button.node));
            // Inside the row, above the painted button: still the action.
            let inside = (row.origin.y + button.rect.origin.y) / 2.0 + 0.5;
            if button.rect.origin.y - row.origin.y > 1.0 {
                assert_eq!(winner(inside), Some(button.node), "rtl={rtl}");
            }
            // Inside the neighbouring editor, just above the row, the real
            // winner is that editor, not the action.
            let above_editor = out
                .layouts
                .iter()
                .find(|l| {
                    matches!(
                        tree.get(l.node).map(|n| &n.kind),
                        Some(mikui_runtime::NodeKind::TextField(_))
                    )
                })
                .expect("neighbouring group editor")
                .node;
            assert_eq!(
                winner(row.origin.y - 2.5),
                Some(above_editor),
                "rtl={rtl}: a tap inside the neighbouring editor goes to that editor"
            );
            // Above the row (the neighbour's bottom border/editor): never it.
            for dy in [0.5, 1.5, 2.5] {
                assert_ne!(
                    winner(row.origin.y - dy),
                    Some(button.node),
                    "rtl={rtl}: tap {dy}px above the row must not hit the action"
                );
            }
            assert!(
                hit_bounds_for(&out.hit_tests, button.node).origin.y >= row.origin.y - 1e-3,
                "rtl={rtl}: target clipped to the row"
            );
        }
    }

    /// A block action squeezed to no width paints nothing and takes no hits;
    /// a narrow one clips its label to its own box (Text treats a zero width
    /// as unlimited, so an unclipped label spilled over its neighbours).
    #[test]
    fn grouped_action_label_never_paints_outside_its_box() {
        use mikui_core::components::{InputGroup, InputGroupAlign::BlockEnd, Textarea};
        let label = "An action label that is much longer than its box";
        let build = |class: &str| {
            CoreMikui::new().child(
                InputGroup::textarea(Textarea::new("")).class(class).action(
                    BlockEnd,
                    Button::new(label)
                        .variant(ButtonVariant::Ghost)
                        .on_press(|| {}),
                ),
            )
        };
        let button_of = |core: &CoreMikui, out: &WalkOutput| {
            *out.layouts
                .iter()
                .find(|l| {
                    matches!(
                        core.tree().get(l.node).map(|n| &n.kind),
                        Some(mikui_runtime::NodeKind::Button(_))
                    )
                })
                .expect("button laid out")
        };
        // 24px group: less than the row's two 13px insets.
        let core = build("w-6");
        let out = walk(&core);
        let button = button_of(&core, &out);
        assert!(button.rect.size.width < 1.0, "{:?}", button.rect);
        assert!(
            !text_primitives(&out.scene)
                .iter()
                .any(|t| t.content == label),
            "an empty action slot paints no label"
        );
        assert!(
            !out.hit_tests.iter().any(|h| h.node == button.node),
            "and takes no hits"
        );
        // 160px group: the label is clipped to the action's own width.
        let core = build("w-40");
        let out = walk(&core);
        let button = button_of(&core, &out);
        let at = out
            .scene
            .primitives
            .iter()
            .position(|p| matches!(p, Primitive::Text(t) if t.content == label))
            .expect("label painted");
        let clip = out.scene.primitives[..at]
            .iter()
            .rev()
            .find_map(|p| match p {
                Primitive::PushClip(r) => Some(*r),
                _ => None,
            })
            .expect("label is inside a clip");
        assert!(clip.origin.x >= button.rect.origin.x - 1e-3);
        assert!(clip.width_end() <= button.rect.width_end() + 1e-3);
    }

    #[test]
    fn autosized_group_editor_grows_with_edits_and_moves_the_footer() {
        use mikui_core::components::{textarea, Button, InputGroup, InputGroupAlign, Textarea};
        use mikui_core::headless::TextareaEditState;

        let mut core = CoreMikui::new().child(
            InputGroup::textarea(Textarea::new("").autosize(true))
                .class("w-80")
                .action(InputGroupAlign::BlockEnd, Button::new("Submit")),
        );
        let editor = core.tree().nodes().find(|node| {
            matches!(&node.kind, NodeKind::Custom { type_name, .. } if type_name == "textarea")
        }).unwrap().id;
        let footer = core
            .tree()
            .nodes()
            .find(|node| matches!(&node.kind, NodeKind::Button(_)))
            .unwrap()
            .id;
        let viewport = Size::new(390.0, 800.0);
        let frame = |out: &WalkOutput, id| {
            out.layouts
                .iter()
                .find(|frame| frame.node == id)
                .unwrap()
                .rect
        };
        let initial = walk_with_viewport(&core, viewport);
        assert_eq!(frame(&initial, editor).size.height, 64.0);
        let value = "one\ntwo\nthree\nfour\nfive";
        textarea::edit(core.tree_mut(), editor, |state| {
            *state = TextareaEditState::from_parts(value, value.len(), None)
        });
        let expanded = walk_with_viewport(&core, viewport);
        assert_eq!(frame(&expanded, editor).size.height, 5.0 * 24.0 + 24.0);
        assert_eq!(
            frame(&expanded, footer).origin.y - frame(&initial, footer).origin.y,
            80.0
        );
        textarea::edit(core.tree_mut(), editor, |state| {
            *state = TextareaEditState::from_parts("", 0, None)
        });
        let shrunk = walk_with_viewport(&core, viewport);
        assert_eq!(frame(&shrunk, editor), frame(&initial, editor));
        assert_eq!(frame(&shrunk, footer), frame(&initial, footer));
    }

    /// Rendered rows, not just the outer box: every configured row, and the
    /// first line of a short explicit editor, must sit fully inside the
    /// painted text viewport at both responsive line heights.
    #[test]
    fn grouped_textarea_text_viewport_shows_its_rows_and_a_short_editor_line() {
        use mikui_core::components::{InputGroup, Textarea};
        for (viewport, leading) in [(1280.0, 20.0), (390.0, 24.0)] {
            for (class, value, lines, outer) in [
                (
                    "",
                    "first\nsecond\nthird",
                    3usize,
                    Some(3.0 * leading + 24.0),
                ),
                ("h-8", "only line", 1, Some(32.0)),
            ] {
                let mut core = CoreMikui::new().child(InputGroup::textarea(
                    Textarea::new(value).rows(3).class(class),
                ));
                let editor = core
                    .tree()
                    .nodes()
                    .find(|n| matches!(&n.kind, mikui_runtime::NodeKind::Custom { .. }))
                    .map(|n| n.id)
                    .expect("textarea node");
                core.tree_mut().focus_text_field(editor);
                let out = walk_with_viewport(&core, Size::new(viewport, 800.0));
                let area = out
                    .layouts
                    .iter()
                    .find(|l| {
                        matches!(
                            core.tree().get(l.node).map(|n| &n.kind),
                            Some(mikui_runtime::NodeKind::Custom { .. })
                        )
                    })
                    .expect("textarea laid out")
                    .rect;
                assert_eq!(Some(area.size.height), outer, "{class} @{viewport}");
                for (n, line) in value.split('\n').enumerate() {
                    let at = out
                        .scene
                        .primitives
                        .iter()
                        .position(|p| matches!(p, Primitive::Text(t) if t.content == line))
                        .unwrap_or_else(|| panic!("line {n} painted: {line}"));
                    let Primitive::Text(text) = &out.scene.primitives[at] else {
                        unreachable!()
                    };
                    let clip = out.scene.primitives[..at]
                        .iter()
                        .rev()
                        .find_map(|p| match p {
                            Primitive::PushClip(r) => Some(*r),
                            _ => None,
                        })
                        .expect("line is inside the text viewport clip");
                    assert!(
                        clip.size.height >= lines as f32 * leading - 1e-3,
                        "{class} @{viewport}: viewport {clip:?} shows {lines} rows"
                    );
                    assert!(
                        text.rect.origin.y >= clip.origin.y - 1e-3
                            && text.rect.height_end() <= clip.height_end() + 1e-3,
                        "{class} @{viewport}: line {n} {:?} inside {clip:?}",
                        text.rect
                    );
                    assert!(clip.height_end() <= area.height_end() + 1e-3);
                }
                // The focused caret is a painted bar and sits inside the same
                // viewport, on the first line.
                let caret_at = out
                    .scene
                    .primitives
                    .iter()
                    .position(|p| matches!(p, Primitive::Quad(q) if (q.rect.size.width - 1.5).abs() < 1e-3))
                    .unwrap_or_else(|| panic!("{class} @{viewport}: caret painted"));
                let Primitive::Quad(caret) = &out.scene.primitives[caret_at] else {
                    unreachable!()
                };
                let caret_clip = out.scene.primitives[..caret_at]
                    .iter()
                    .rev()
                    .find_map(|p| match p {
                        Primitive::PushClip(r) => Some(*r),
                        _ => None,
                    })
                    .expect("caret is inside the text viewport clip");
                assert!(
                    caret.rect.origin.y >= caret_clip.origin.y - 1e-3
                        && caret.rect.height_end() <= caret_clip.height_end() + 1e-3,
                    "{class} @{viewport}: caret {:?} inside {caret_clip:?}",
                    caret.rect
                );
            }
        }
    }

    /// In a narrow group the editor can shrink to a few pixels. Its
    /// placeholder must stay inside the editor's own box instead of running
    /// over the add-on and action beside it.
    #[test]
    fn grouped_editor_placeholder_is_clipped_to_the_editor_box() {
        use mikui_core::components::{InputGroup, InputGroupAlign::InlineEnd, TextField};
        let core = CoreMikui::new().child(
            InputGroup::new(TextField::new("").placeholder("Project name"))
                .class("w-28")
                .addon(InlineEnd, ".dev")
                .action(
                    InlineEnd,
                    Button::new("Check")
                        .variant(ButtonVariant::Ghost)
                        .on_press(|| {}),
                ),
        );
        let out = walk(&core);
        let editor = out
            .layouts
            .iter()
            .find(|l| {
                matches!(
                    core.tree().get(l.node).map(|n| &n.kind),
                    Some(mikui_runtime::NodeKind::TextField(_))
                )
            })
            .expect("editor laid out")
            .rect;
        assert!(editor.size.width < 40.0, "squeezed: {editor:?}");
        let ink = out
            .scene
            .primitives
            .iter()
            .position(|p| matches!(p, Primitive::Text(t) if t.content == "Project name"));
        if let Some(at) = ink {
            let clip = out.scene.primitives[..at]
                .iter()
                .rev()
                .find_map(|p| match p {
                    Primitive::PushClip(r) => Some(*r),
                    _ => None,
                })
                .expect("placeholder is inside a clip");
            assert!(clip.origin.x >= editor.origin.x - 1e-3);
            assert!(clip.width_end() <= editor.width_end() + 1e-3);
        }
    }

    /// #270: `NodeKind::Card` paints the same themed chrome
    /// `render_view`'s `bg-card` escape hatch painted, and recurses into
    /// its children — it is a container, not a leaf (mikui-layout treats it
    /// identically to `View`).
    #[test]
    fn card_node_paints_chrome_and_recurses_into_children() {
        let core = CoreMikui::new().child(Card::new().class("p-6").child(CoreText::new("inside")));
        let out = walk(&core);

        // `components::card` paints a `Quad` or (under the `slug` feature,
        // which is this crate's own default) a `PlacedVectorPath` pair —
        // either way, chrome primitives beyond the child's own `Text` must
        // have been pushed.
        let non_text_primitives = out
            .scene
            .primitives
            .iter()
            .filter(|p| !matches!(p, Primitive::Text(_)))
            .count();
        assert!(
            non_text_primitives >= 1,
            "card must paint its chrome as at least one non-text primitive"
        );

        let texts = text_primitives(&out.scene);
        assert_eq!(texts.len(), 1, "card's child text must still render");
        assert_eq!(texts[0].content, "inside");

        // Card itself + the text child = 2 layout entries.
        assert_eq!(out.layouts.len(), 2);
    }

    /// #415: unlike `bg-card` (a `View`'s opt-in chrome, which stays flat)
    /// and `components::card`'s list-row/inspector-row callers, a `Card`
    /// node always resolves `theme.card_elevated()` — so it must always
    /// paint the `shadow-sm`-equivalent elevation shadow too. #481 round 8
    /// collapsed the old `slug`-forked pair of tests this replaces into
    /// this one: every shadow is always exactly one `Primitive::Shadow`,
    /// regardless of the feature.
    #[test]
    fn card_node_paints_the_elevation_shadow() {
        let core = CoreMikui::new().child(Card::new().child(CoreText::new("inside")));
        let out = walk(&core);
        assert!(
            out.scene
                .primitives
                .iter()
                .any(|p| matches!(p, Primitive::Shadow(_))),
            "a Card node must paint a Shadow primitive (#415)"
        );
    }

    /// #382: `mikui-graphics`'s paint walker previously hit-tested only
    /// `Button`/`TextField` — no other `NodeKind` ever produced a
    /// [`HitTestEntry`], so none could become [`WalkOptions::hovered_node`].
    /// `render_card` now registers one: a hover-only, never-activating
    /// region (`action: None`, `disabled: false`, no touch-target
    /// widening — a `Card` has no press action of its own to fire).
    #[test]
    fn card_node_registers_a_hover_only_hit_test_entry_matching_its_painted_rect() {
        let core = CoreMikui::new().child(Card::new().child(CoreText::new("inside")));
        let out = walk(&core);
        assert_eq!(
            out.hit_tests.len(),
            1,
            "a Card with no interactive children must register exactly its own entry"
        );
        let hit = &out.hit_tests[0];
        assert_eq!(hit.action, None, "a Card has no press action to fire");
        assert!(!hit.disabled);
        let card_layout = out
            .layouts
            .iter()
            .find(|l| l.node == hit.node)
            .expect("the card must have its own layout entry")
            .rect;
        assert_eq!(hit.rect, card_layout);
    }

    /// #382 acceptance criterion: widens #294's `Button` hover-override
    /// precedent to `Card` — unlike a `Button`, a `Card` has no built-in
    /// `active_*` hover fallback, so only a class-declared `hover:`
    /// override changes anything, and it must cascade to the card's own
    /// children the same way a declared `text-*`/`bg-*` class already does
    /// (`card_ambient_foreground`/`card_ambient_background`).
    #[test]
    fn hover_state_variant_overrides_card_fill_and_cascades_to_children_only_while_hovered() {
        // #382: a `Card`'s own fill paints as a `Primitive::Quad` without
        // the `slug` feature, or a `Primitive::VectorPath` under it (this
        // crate's own default — see `render_card`'s doc comment) — unlike
        // `render_button`, which always paints a plain `Quad` regardless of
        // feature, so this closure (unlike the `Button` hover test's own)
        // must check both lanes.
        let find_fill = |out: &WalkOutput| {
            out.scene
                .primitives
                .iter()
                .find_map(|p| match p {
                    Primitive::Quad(q) => Some(q.fill),
                    #[cfg(feature = "slug")]
                    Primitive::VectorPath(v) => v.fill_color,
                    _ => None,
                })
                .expect("card must paint a quad or vector-path fill")
        };

        let core = CoreMikui::new().child(
            Card::new()
                .class("hover:bg-accent hover:text-accent-foreground")
                .child(CoreText::new("inside")),
        );
        let not_hovered = walk(&core);
        let card_id = not_hovered.hit_tests[0].node;
        let idle_fill = find_fill(&not_hovered);

        let registry = WgpuRendererRegistry::with_defaults();
        let text_system = BitmapTextSystem::new();
        let hovered_options = WalkOptions {
            viewport: Size::new(800.0, 600.0),
            theme: WgpuTheme::default(),
            text_system: &text_system,
            slug_font_id: None,
            slug_font_id_bold: None,
            slug_font_id_medium: None,
            caret_visible: true,
            focus_ring_fade_delta: 1.0,
            scroll_offsets: &HashMap::new(),
            hovered_node: Some(card_id),
            armed_node: None,
            focused_node: None,
            root_backdrop: None,
            blend_space: BlendSpace::Linear,
        };
        let hovered_out =
            walk_app_tree(core.tree(), &registry, &hovered_options).expect("walk hovered");
        let hovered_fill = find_fill(&hovered_out);
        assert_eq!(
            hovered_fill,
            color_role_fill(ColorRole::Accent, &WgpuTheme::default()),
            "hover: override must win while the pointer hovers this exact card"
        );
        assert_ne!(
            idle_fill, hovered_fill,
            "the un-hovered walk must keep the idle fill"
        );

        let texts = text_primitives(&hovered_out.scene);
        assert_eq!(
            texts[0].style.color,
            color_role_foreground(ColorRole::AccentForeground, &WgpuTheme::default()),
            "hover: text override must cascade to the card's own child text, \
             the same way a declared text-*/bg-* class already does"
        );

        // A hover on some *other* `NodeId` must not apply the override —
        // the exact-match condition, not "hover is active anywhere" (#294's
        // own `Button` precedent, mirrored here).
        let other_id = NodeId::from_raw(card_id.index().wrapping_add(1), card_id.generation());
        let mismatched_options = WalkOptions {
            hovered_node: Some(other_id),
            armed_node: None,
            focused_node: None,
            ..hovered_options
        };
        let mismatched_out =
            walk_app_tree(core.tree(), &registry, &mismatched_options).expect("walk mismatched");
        assert_eq!(
            find_fill(&mismatched_out),
            idle_fill,
            "hovering a different node must not override this card's fill"
        );
    }

    /// #382: unlike `Button`, a `Card` has no built-in `active_*` hover
    /// fallback look — hovering one with no `hover:` class declared must
    /// paint exactly the same fill/foreground as the idle walk. (A real
    /// `WgpuApp` never actually reaches this case — `update_hovered_node`'s
    /// widened filter only ever reports a `Card` as hovered when its
    /// `ResolvedStyle::hover` is `Some` — but nothing at this layer enforces
    /// that filter, so it's tested directly here, same as [`WalkOptions::
    /// hovered_node`]'s own doc comment documents for `Button`.)
    #[test]
    fn hovering_a_card_with_no_hover_class_leaves_its_chrome_unchanged() {
        let core = CoreMikui::new().child(Card::new().child(CoreText::new("inside")));
        let idle_out = walk(&core);
        let card_id = idle_out.hit_tests[0].node;

        let registry = WgpuRendererRegistry::with_defaults();
        let text_system = BitmapTextSystem::new();
        let hovered_options = WalkOptions {
            viewport: Size::new(800.0, 600.0),
            theme: WgpuTheme::default(),
            text_system: &text_system,
            slug_font_id: None,
            slug_font_id_bold: None,
            slug_font_id_medium: None,
            caret_visible: true,
            focus_ring_fade_delta: 1.0,
            scroll_offsets: &HashMap::new(),
            hovered_node: Some(card_id),
            armed_node: None,
            focused_node: None,
            root_backdrop: None,
            blend_space: BlendSpace::Linear,
        };
        let hovered_out =
            walk_app_tree(core.tree(), &registry, &hovered_options).expect("walk hovered");

        // #382: a `Card`'s own fill paints as a `Primitive::Quad` without
        // the `slug` feature, or a `Primitive::VectorPath` under it (this
        // crate's own default — see `render_card`'s doc comment) — unlike
        // `render_button`, which always paints a plain `Quad` regardless of
        // feature, so this closure (unlike the `Button` hover test's own)
        // must check both lanes.
        let find_fill = |out: &WalkOutput| {
            out.scene
                .primitives
                .iter()
                .find_map(|p| match p {
                    Primitive::Quad(q) => Some(q.fill),
                    #[cfg(feature = "slug")]
                    Primitive::VectorPath(v) => v.fill_color,
                    _ => None,
                })
                .expect("card must paint a quad or vector-path fill")
        };
        assert_eq!(find_fill(&idle_out), find_fill(&hovered_out));
        assert_eq!(
            text_primitives(&idle_out.scene)[0].style.color,
            text_primitives(&hovered_out.scene)[0].style.color
        );
    }

    /// #382 ancestor-semantics decision: a `Card` wrapping a `Button` never
    /// itself wins the hit test at a point the inner `Button` already
    /// claims — `render_card` pushes its own [`HitTestEntry`] before
    /// [`walk_children`], so the `Button`'s later entry lands topmost and
    /// [`crate::pointer::hit_test`]'s reverse-paint-order resolution picks
    /// it first. The `Card`'s own entry only ever matters outside every
    /// descendant's claimed region.
    #[test]
    fn a_button_inside_a_card_wins_the_hit_test_over_the_cards_own_entry() {
        let core = CoreMikui::new().child(Card::new().child(Button::new("Go").on_press(|| {})));
        let out = walk(&core);

        let button_layout = out
            .layouts
            .iter()
            .find(|l| {
                out.hit_tests
                    .iter()
                    .any(|h| h.node == l.node && h.action.is_some())
            })
            .expect("the button must have a layout entry")
            .rect;
        let center = Point::new(
            button_layout.origin.x + button_layout.size.width / 2.0,
            button_layout.origin.y + button_layout.size.height / 2.0,
        );
        let hit = pointer::hit_test(&out.hit_tests, center)
            .expect("a press at the button's own center must hit something");
        assert!(
            hit.action.is_some(),
            "the inner Button's own hit test must win over the ancestor Card's \
             (whose entry always carries action: None) — got a hit with no action"
        );
    }

    /// #505: `render_scroll_area` must paint a rounded border/background
    /// container — previously it painted no box of its own at all, just a
    /// hard rectangular clip scope. Checks both lanes `components::card`
    /// can resolve through (mirroring `card.rs`'s own
    /// `card_emits_a_fill_path_and_a_border_annulus_path` /
    /// `card_emits_a_single_filled_quad` split): a stroked `Quad` with a
    /// nonzero `corner_radii` off `slug`, or a fill + border `VectorPath`
    /// pair under the default `slug` feature — and that whichever one it
    /// is, it paints *before* the `PushClip` scope (same paint-before-
    /// children order [`render_card`] uses for its own chrome), not after.
    #[test]
    fn scroll_area_paints_a_rounded_border_container_before_its_clip_scope() {
        let core =
            CoreMikui::new().child(ScrollArea::new().class("h-16").child(CoreText::new("row")));
        let out = walk(&core);

        let clip_index = out
            .scene
            .primitives
            .iter()
            .position(|p| matches!(p, Primitive::PushClipRounded(_, _)))
            .expect("a ScrollArea must open a PushClipRounded scope (#511)");
        let expected_radius = WgpuTheme::default().scroll_area_container().corner_radius;
        assert!(
            expected_radius > 0.0,
            "precondition: the container style itself must carry a nonzero radius"
        );

        #[cfg(not(feature = "slug"))]
        {
            let border = out.scene.primitives[..clip_index]
                .iter()
                .find_map(|p| match p {
                    Primitive::Quad(q) => Some(q),
                    _ => None,
                })
                .expect("a border Quad must paint before the clip scope");
            assert!(
                border.stroke.is_some(),
                "the container chrome must stroke a border"
            );
            assert_eq!(
                border.corner_radii,
                CornerRadii::all(expected_radius),
                "the container's corner radius must match scroll_area_container()"
            );
        }
        #[cfg(feature = "slug")]
        {
            let paths: Vec<_> = out.scene.primitives[..clip_index]
                .iter()
                .filter(|p| matches!(p, Primitive::VectorPath(_)))
                .collect();
            assert_eq!(
                paths.len(),
                2,
                "the container chrome must paint a fill path and a separate \
                 border annulus path (see components::card's own vector lane)"
            );
        }
    }

    /// #513 review follow-up: a row's `border-b` divider spans this box's
    /// full width, flush with both its rounded corners, so a hard
    /// rectangular clip (#336) alone lets a divider that scrolls near a
    /// corner paint straight through the #505 rounding there. Mirrors
    /// `examples/shadcn-parity`'s own 10-row fixture (9 `border-b` rows +
    /// 1 bare last row, 38px/37px tall respectively) and the reviewer's
    /// own repro: a 35px offset puts row 1's divider (unscrolled content
    /// y 37..38) at screen y 2..3 inside this box — squarely inside the
    /// 8px corner radius.
    #[test]
    fn scroll_area_divider_near_a_scrolled_corner_no_longer_spans_the_full_rounded_width() {
        let mut area = ScrollArea::new().class("h-48 w-80");
        for n in 1..=10 {
            let class = if n < 10 {
                "text-sm py-2 px-3 border-b"
            } else {
                "text-sm py-2 px-3"
            };
            area = area.child(CoreText::new(format!("Item {n:02}")).class(class));
        }
        let core = CoreMikui::new().child(area);
        let scroll_id = core.tree().get(core.tree().root()).unwrap().children[0];

        let mut offsets = HashMap::new();
        offsets.insert(scroll_id, 35.0);
        let out = walk_with_scroll_offsets(&core, &offsets);

        let scroll_rect = out
            .layouts
            .iter()
            .find(|l| l.node == scroll_id)
            .expect("ScrollArea has a layout rect")
            .rect;
        let theme = WgpuTheme::default();
        let border_color = theme.tokens.border;

        let dividers: Vec<_> = out
            .scene
            .primitives
            .iter()
            .filter_map(|p| match p {
                Primitive::Quad(q) if q.fill == border_color && q.stroke.is_none() => Some(*q),
                _ => None,
            })
            .collect();

        let near_top_corner: Vec<_> = dividers
            .iter()
            .filter(|q| q.rect.origin.y - scroll_rect.origin.y < 8.0)
            .collect();
        assert!(
            !near_top_corner.is_empty(),
            "precondition: at this 35px offset at least one row divider \
             must land inside the top 8px corner band, or this test isn't \
             exercising the #513 bug at all — dividers={dividers:?}, \
             box={scroll_rect:?}"
        );
        for divider in near_top_corner {
            assert!(
                divider.rect.origin.x > scroll_rect.origin.x + 0.01,
                "a divider inside the top corner band must no longer touch \
                 the box's left edge: {divider:?} vs box {scroll_rect:?}"
            );
            assert!(
                divider.rect.width_end() < scroll_rect.width_end() - 0.01,
                "a divider inside the top corner band must no longer touch \
                 the box's right edge: {divider:?} vs box {scroll_rect:?}"
            );
        }
    }

    /// #513 review round 4: clearing the *outer* radius (the test above)
    /// isn't enough — a divider must also clear the border's own inner
    /// boundary (inset by the hairline, with a correspondingly smaller
    /// radius), or it still lands inside the border's own annular band
    /// and overpaints it. Mirrors the fixture above at the same 35px
    /// offset: the reviewer's own repro point (3.5, 2.5) — inside the
    /// annulus between the inner 7px and outer 8px radius — must no
    /// longer be covered by any divider.
    #[test]
    fn scroll_area_divider_near_a_scrolled_corner_no_longer_overlaps_the_border_annulus() {
        let mut area = ScrollArea::new().class("h-48 w-80");
        for n in 1..=10 {
            let class = if n < 10 {
                "text-sm py-2 px-3 border-b"
            } else {
                "text-sm py-2 px-3"
            };
            area = area.child(CoreText::new(format!("Item {n:02}")).class(class));
        }
        let core = CoreMikui::new().child(area);
        let scroll_id = core.tree().get(core.tree().root()).unwrap().children[0];

        let mut offsets = HashMap::new();
        offsets.insert(scroll_id, 35.0);
        let out = walk_with_scroll_offsets(&core, &offsets);

        let scroll_rect = out
            .layouts
            .iter()
            .find(|l| l.node == scroll_id)
            .expect("ScrollArea has a layout rect")
            .rect;
        let theme = WgpuTheme::default();
        let border_color = theme.tokens.border;
        let probe = Point::new(scroll_rect.origin.x + 3.5, scroll_rect.origin.y + 2.5);

        let covering_divider = out.scene.primitives.iter().find(|p| match p {
            Primitive::Quad(q) if q.fill == border_color && q.stroke.is_none() => {
                q.rect.origin.x <= probe.x
                    && probe.x <= q.rect.width_end()
                    && q.rect.origin.y <= probe.y
                    && probe.y <= q.rect.height_end()
            }
            _ => false,
        });
        assert!(
            covering_divider.is_none(),
            "no divider must cover {probe:?} — it lies inside the border's \
             own annulus at this box's rounded corner, not past it: \
             covering divider {covering_divider:?}, box {scroll_rect:?}"
        );
    }

    /// #536 finding 2: `reinset_hairline_dividers_to_rounded_corners` used
    /// to require a divider to span `inner_rect`'s *full* width before
    /// trimming it at all — true for the bare `w-80 h-48` fixture above,
    /// but a horizontally padded container (`px-1`) lays its rows out
    /// narrower than `inner_rect` (inset by that padding on top of the
    /// border), so a divider flush with the *padded* content's own edges
    /// never matched the exact-width check and the whole function
    /// silently no-op'd for every quad — even though, at a scrolled-near
    /// corner, the divider still reaches well inside the unsafe band.
    /// Mirrors the bare fixture above at the same 35px offset, just with
    /// `px-1` added to the `ScrollArea` itself.
    #[test]
    fn scroll_area_divider_in_a_horizontally_padded_container_no_longer_bleeds_into_the_rounded_corner(
    ) {
        let mut area = ScrollArea::new().class("h-48 w-80 px-1");
        for n in 1..=10 {
            let class = if n < 10 {
                "text-sm py-2 border-b"
            } else {
                "text-sm py-2"
            };
            area = area.child(CoreText::new(format!("Item {n:02}")).class(class));
        }
        let core = CoreMikui::new().child(area);
        let scroll_id = core.tree().get(core.tree().root()).unwrap().children[0];

        let mut offsets = HashMap::new();
        offsets.insert(scroll_id, 35.0);
        let out = walk_with_scroll_offsets(&core, &offsets);

        let scroll_rect = out
            .layouts
            .iter()
            .find(|l| l.node == scroll_id)
            .expect("ScrollArea has a layout rect")
            .rect;
        let theme = WgpuTheme::default();
        let border_color = theme.tokens.border;

        let dividers: Vec<_> = out
            .scene
            .primitives
            .iter()
            .filter_map(|p| match p {
                Primitive::Quad(q) if q.fill == border_color && q.stroke.is_none() => Some(*q),
                _ => None,
            })
            .collect();

        // Precondition: with `px-1` (4px/side), a row's own divider must
        // be narrower than the box by more than the hairline-only inset
        // the bare fixture gets — otherwise this test isn't exercising
        // the padded case at all, and would pass even with the old,
        // exact-full-width-only gate still in place.
        let padded_divider = dividers
            .iter()
            .find(|q| q.rect.origin.y - scroll_rect.origin.y < 8.0)
            .expect(
                "precondition: at this 35px offset at least one row divider \
                 must land inside the top 8px corner band",
            );
        assert!(
            padded_divider.rect.origin.x - scroll_rect.origin.x > 1.5,
            "precondition: the px-1 padding must inset the divider's own \
             left edge well past the bare hairline-only inset, or this \
             test doesn't actually exercise a narrower-than-`inner_rect` \
             divider: {padded_divider:?}, box {scroll_rect:?}"
        );

        for divider in dividers
            .iter()
            .filter(|q| q.rect.origin.y - scroll_rect.origin.y < 8.0)
        {
            assert!(
                divider.rect.origin.x > scroll_rect.origin.x + 1.5,
                "a divider inside the top corner band must stay clear of \
                 the box's rounded left corner even though it never \
                 touched the box's left edge in the first place: \
                 {divider:?} vs box {scroll_rect:?}"
            );
            assert!(
                divider.rect.width_end() < scroll_rect.width_end() - 1.5,
                "a divider inside the top corner band must stay clear of \
                 the box's rounded right corner even though it never \
                 touched the box's right edge in the first place: \
                 {divider:?} vs box {scroll_rect:?}"
            );
            // #536 finding 2's "never widened" guarantee: the fix must
            // only ever shrink a divider's own span, never re-derive it
            // out past whatever (already padding-narrowed) edges it
            // started at.
            assert!(
                divider.rect.origin.x >= scroll_rect.origin.x + 4.0 - 0.01,
                "the trimmed divider must never start to the left of the \
                 px-1-padded content's own left edge: {divider:?} vs box \
                 {scroll_rect:?}"
            );
            assert!(
                divider.rect.width_end() <= scroll_rect.width_end() - 4.0 + 0.01,
                "the trimmed divider must never end to the right of the \
                 px-1-padded content's own right edge: {divider:?} vs box \
                 {scroll_rect:?}"
            );
        }
    }

    /// #536 finding 2, direct unit coverage: a divider narrower than
    /// `inner_rect` (as a `px-*` container's rows are) only has the one
    /// edge that actually overlaps the unsafe corner band trimmed —
    /// never the other, already-safe one, and never re-derived out past
    /// either of its own original edges. A divider entirely inside the
    /// safe interior (far from both the top and bottom edge) comes back
    /// byte-for-byte unchanged.
    #[test]
    fn reinset_hairline_dividers_only_trims_the_edge_that_overlaps_the_corner_band() {
        let inner_rect = Rect::new(Point::new(0.0, 0.0), Size::new(100.0, 50.0));
        let inner_radius = 8.0;
        let hairline = 1.0;

        // Flush with the top edge, narrower than `inner_rect` on both
        // sides (a `px-*`-padded row's own divider) — its left edge (at
        // x=5) overlaps the unsafe band (`rounded_corner_inset(0, 8) ==
        // 8`, so the safe interior only starts at x=8), but its right
        // edge (at x=85) sits well inside it (safe interior ends at
        // x=92).
        let padded_divider = Quad {
            rect: Rect::new(Point::new(5.0, 0.0), Size::new(80.0, hairline)),
            fill: Color::TRANSPARENT,
            corner_radii: CornerRadii::all(0.0),
            stroke: None,
        };
        // Comfortably inside the safe interior both vertically (25px
        // from either edge, past the 8px `max_radius`) and horizontally
        // — must not move at all.
        let interior_divider = Quad {
            rect: Rect::new(Point::new(10.0, 25.0), Size::new(50.0, hairline)),
            fill: Color::TRANSPARENT,
            corner_radii: CornerRadii::all(0.0),
            stroke: None,
        };
        let interior_before = interior_divider.rect;

        let mut primitives = vec![
            Primitive::Quad(padded_divider),
            Primitive::Quad(interior_divider),
        ];
        reinset_hairline_dividers_to_rounded_corners(
            &mut primitives,
            inner_rect,
            inner_radius,
            hairline,
        );

        let Primitive::Quad(trimmed) = &primitives[0] else {
            panic!("expected a Quad primitive");
        };
        assert!(
            trimmed.rect.origin.x > 5.0 + 0.01,
            "the left edge overlaps the unsafe band and must be trimmed \
             inward: {trimmed:?}"
        );
        assert!(
            (trimmed.rect.width_end() - 85.0).abs() < 0.01,
            "the right edge already sits inside the safe interior and \
             must stay exactly where it started, never re-derived out to \
             a different edge: {trimmed:?}"
        );

        let Primitive::Quad(unchanged) = &primitives[1] else {
            panic!("expected a Quad primitive");
        };
        assert_eq!(
            unchanged.rect, interior_before,
            "a divider entirely inside the safe interior must come back \
             byte-for-byte unchanged"
        );
    }

    /// #267 review follow-up, direct unit coverage: a divider nested
    /// inside an active `PushTransform`/`PopTransform` scope (e.g. a row
    /// scaled down via `set_scale`) must be tested against its real,
    /// transformed footprint, not its pre-transform `rect` alone — or a
    /// divider whose transformed position has moved well clear of the
    /// corners still gets trimmed as if it never moved. Mirrors the
    /// bare #513 fixture above (flush with the top edge, full width) but
    /// wraps it in a transform scope that scales it by `0.5` around a
    /// pivot `20px` below it — halving that distance moves its real top
    /// edge to `y = 10.0`, clear of the `8px` `max_radius` band — so,
    /// unlike the untransformed case, it must come back untouched.
    #[test]
    fn reinset_hairline_dividers_leaves_a_transformed_divider_alone_once_its_real_position_clears_the_corner_band(
    ) {
        let inner_rect = Rect::new(Point::new(0.0, 0.0), Size::new(100.0, 50.0));
        let inner_radius = 8.0;
        let hairline = 1.0;

        let divider = Quad {
            rect: Rect::new(Point::new(0.0, 0.0), Size::new(100.0, hairline)),
            fill: Color::TRANSPARENT,
            corner_radii: CornerRadii::all(0.0),
            stroke: None,
        };
        let divider_before = divider.rect;
        let mut primitives = vec![
            Primitive::PushTransform(NodeTransform {
                pivot: Point::new(50.0, 20.0),
                rotation: 0.0,
                scale: 0.5,
                opacity: 1.0,
            }),
            Primitive::Quad(divider),
            Primitive::PopTransform,
        ];

        reinset_hairline_dividers_to_rounded_corners(
            &mut primitives,
            inner_rect,
            inner_radius,
            hairline,
        );

        let Primitive::Quad(unchanged) = &primitives[1] else {
            panic!("expected a Quad primitive");
        };
        assert_eq!(
            unchanged.rect, divider_before,
            "a divider whose transformed position clears the corner band \
             entirely must come back byte-for-byte unchanged, not trimmed \
             as if it were still flush with the untransformed edge: \
             {unchanged:?}"
        );
    }

    /// #267 review follow-up, direct unit coverage: the fix above isn't
    /// just "skip trimming under any active transform" — a divider whose
    /// transformed position *does* still land inside the unsafe band
    /// must still be trimmed, by the amount its real (transformed)
    /// geometry needs, mapped back into its own local (pre-transform)
    /// space. A divider flush with both of `inner_rect`'s edges (like
    /// the bare #513 fixture) is scaled by `0.9` around a pivot pinned to
    /// its own right edge and top edge (`(100.0, 0.0)`) — the right edge
    /// never moves (it's the pivot), the left edge moves in by a tenth of
    /// the divider's own width (`0.0` to `10.0`), and the whole thing
    /// stays flush with the top edge (`y` unchanged), so
    /// only the left-safe/right-overlapping half of the usual trim
    /// applies, hand-verified against the exact `Affine2`/
    /// `rounded_corner_inset` math below.
    #[test]
    fn reinset_hairline_dividers_trims_a_transformed_divider_by_the_right_amount_in_local_space() {
        let inner_rect = Rect::new(Point::new(0.0, 0.0), Size::new(100.0, 50.0));
        let inner_radius = 8.0;
        let hairline = 1.0;

        // Transformed footprint: x in [10.0, 100.0], y in [0.0, 0.9] (hand-
        // derived from `Affine2::around_pivot((100,0), 0.0, 0.9)`: a=d=0.9,
        // tx=10.0, ty=0.0). `dist_from_top == 0.0` (flush with the top
        // edge) needs the full `inner_radius` (`8.0`) of inset, so the
        // safe interior is `[8.0, 92.0]` — clear of the transformed left
        // edge (`10.0`, already safe) but cutting into the transformed
        // right edge (`100.0` trims to `92.0`).
        let divider = Quad {
            rect: Rect::new(Point::new(0.0, 0.0), Size::new(100.0, hairline)),
            fill: Color::TRANSPARENT,
            corner_radii: CornerRadii::all(0.0),
            stroke: None,
        };
        let mut primitives = vec![
            Primitive::PushTransform(NodeTransform {
                pivot: Point::new(100.0, 0.0),
                rotation: 0.0,
                scale: 0.9,
                opacity: 1.0,
            }),
            Primitive::Quad(divider),
            Primitive::PopTransform,
        ];

        reinset_hairline_dividers_to_rounded_corners(
            &mut primitives,
            inner_rect,
            inner_radius,
            hairline,
        );

        let Primitive::Quad(trimmed) = &primitives[1] else {
            panic!("expected a Quad primitive");
        };
        // Mapped back through the inverse of the same `Affine2` (`a' = d'
        // = 1/0.9`, `tx' = -100/9`): the untouched transformed left edge
        // (`10.0`, already safe) maps back to exactly local `x = 0.0`
        // (the divider's own original left edge, confirming the
        // left-safe side is left alone, not re-derived), and the
        // trimmed transformed right edge (`92.0`) maps back to local
        // `x = 820.0 / 9.0 ≈ 91.111` — not `92.0`, the *transformed*
        // value, which would be the bug this test guards against (the
        // fix must undo the scale, not just copy the transformed number
        // straight into local space).
        assert!(
            trimmed.rect.origin.x.abs() < 0.01,
            "the already-safe left edge must map back to exactly its own \
             original local x = 0.0, not move at all: {trimmed:?}"
        );
        assert!(
            (trimmed.rect.width_end() - 820.0 / 9.0).abs() < 0.01,
            "the trimmed right edge must map back through the inverse \
             transform to local x = 820/9 ≈ 91.111, not the untransformed \
             92.0 the bug would have produced: {trimmed:?}"
        );
    }

    /// #267 review follow-up, direct unit coverage: an active *rotation*
    /// must leave a divider untouched entirely, not attempt the
    /// pure-scale-only inverse math an earlier draft of this fix used
    /// unconditionally. A rotation mixes the x/y axes, so "distance from
    /// a straight top/bottom edge" no longer describes the divider's own
    /// local `y` at all once rotated — the corner-inset premise doesn't
    /// apply, and (an advisor review caught this before it shipped)
    /// naively dividing the trimmed transformed-space edges back out by
    /// the affine's own `a`/`d` either divides by zero (`a == 0` at a
    /// clean 90° rotation, exactly this fixture) or, at another angle,
    /// silently drops the real trim amount. A 100-wide, 1-tall divider
    /// flush with the top edge (would ordinarily take the full `8.0`
    /// corner inset) is rotated 90° around `pivot (1.5, 1.5)` — hand-
    /// derived to put its 1px-wide transformed footprint at `x ∈ [2.0,
    /// 3.0]`, `y ∈ [0.0, 100.0]`: squarely inside the unsafe band
    /// vertically (`dist_from_top == 0.0`) *and* needing a genuine
    /// horizontal clip (the safe interior starts at `x = 8.0`, well past
    /// the sliver's own `[2.0, 3.0]`) — so unlike the two tests above,
    /// skipping only when nothing needs trimming wouldn't save this one;
    /// only the rotation gate itself does.
    #[test]
    fn reinset_hairline_dividers_leaves_a_rotated_divider_untouched_even_when_an_unrotated_one_would_need_trimming(
    ) {
        let inner_rect = Rect::new(Point::new(0.0, 0.0), Size::new(100.0, 50.0));
        let inner_radius = 8.0;
        let hairline = 1.0;

        let divider = Quad {
            rect: Rect::new(Point::new(0.0, 0.0), Size::new(100.0, hairline)),
            fill: Color::TRANSPARENT,
            corner_radii: CornerRadii::all(0.0),
            stroke: None,
        };
        let divider_before = divider.rect;
        let mut primitives = vec![
            Primitive::PushTransform(NodeTransform {
                pivot: Point::new(1.5, 1.5),
                rotation: std::f32::consts::FRAC_PI_2,
                scale: 1.0,
                opacity: 1.0,
            }),
            Primitive::Quad(divider),
            Primitive::PopTransform,
        ];

        reinset_hairline_dividers_to_rounded_corners(
            &mut primitives,
            inner_rect,
            inner_radius,
            hairline,
        );

        let Primitive::Quad(unchanged) = &primitives[1] else {
            panic!("expected a Quad primitive");
        };
        assert_eq!(
            unchanged.rect, divider_before,
            "a divider under an active rotation must come back \
             byte-for-byte unchanged, even though its untransformed \
             local rect alone would ordinarily need the full corner \
             inset: {unchanged:?}"
        );
    }

    /// #267 review follow-up, end-to-end repro: a `ScrollArea.h-48.w-80`
    /// containing one `Text.text-sm.py-2.border-t` row — the row's own
    /// top-flush divider lands inside the top corner band even with no
    /// scroll offset at all (it's the very first/only row) — scaled to
    /// `0.5` must no longer trim that divider, since its real,
    /// transformed position moves well clear of the corners. A matching
    /// unscaled control proves this geometry really does trigger the
    /// #513 trim mechanism in the first place, or this test would prove
    /// nothing either way.
    #[test]
    fn scroll_area_divider_on_a_scaled_down_row_is_not_trimmed_once_its_transformed_position_clears_the_corner(
    ) {
        fn build(scale: Option<f32>) -> (CoreMikui, NodeId) {
            let mut core = CoreMikui::new().child(
                ScrollArea::new()
                    .class("h-48 w-80")
                    .child(CoreText::new("Row").class("text-sm py-2 border-t")),
            );
            let scroll_id = core.tree().get(core.tree().root()).unwrap().children[0];
            if let Some(scale) = scale {
                let text_id = core.tree().get(scroll_id).unwrap().children[0];
                assert!(core.tree_mut().set_scale(text_id, scale));
            }
            (core, scroll_id)
        }

        fn divider_and_scroll_rect(core: &CoreMikui, scroll_id: NodeId) -> (Quad, Rect) {
            let out = walk(core);
            let scroll_rect = out
                .layouts
                .iter()
                .find(|l| l.node == scroll_id)
                .expect("ScrollArea has a layout rect")
                .rect;
            let theme = WgpuTheme::default();
            let border_color = theme.tokens.border;
            let divider = out
                .scene
                .primitives
                .iter()
                .find_map(|p| match p {
                    Primitive::Quad(q) if q.fill == border_color && q.stroke.is_none() => Some(*q),
                    _ => None,
                })
                .expect("the row's own border-t must produce a hairline divider quad");
            (divider, scroll_rect)
        }

        let (control_core, control_scroll_id) = build(None);
        let (control_divider, control_scroll_rect) =
            divider_and_scroll_rect(&control_core, control_scroll_id);
        assert!(
            control_divider.rect.origin.y - control_scroll_rect.origin.y < 8.0,
            "precondition: the row's own top-flush border-t divider must \
             land inside the top corner band even unscaled, or this test \
             isn't exercising the #513 trim mechanism at all: \
             {control_divider:?} vs box {control_scroll_rect:?}"
        );
        assert!(
            control_divider.rect.origin.x > control_scroll_rect.origin.x + 0.01,
            "precondition: the unscaled control's divider must actually \
             be trimmed inward, or this test can't tell a trimmed divider \
             from an untrimmed one: {control_divider:?}"
        );

        let (scaled_core, scaled_scroll_id) = build(Some(0.5));
        let (scaled_divider, scaled_scroll_rect) =
            divider_and_scroll_rect(&scaled_core, scaled_scroll_id);
        assert!(
            (scaled_divider.rect.origin.x - scaled_scroll_rect.origin.x).abs() < 1.5,
            "a divider whose real, transformed position has moved clear \
             of the corner band must be left flush with the box's own \
             left edge, not trimmed inward as if it were still touching \
             the corner: {scaled_divider:?} vs box {scaled_scroll_rect:?}"
        );
        assert!(
            (scaled_divider.rect.width_end() - scaled_scroll_rect.width_end()).abs() < 1.5,
            "a divider whose real, transformed position has moved clear \
             of the corner band must be left flush with the box's own \
             right edge too: {scaled_divider:?} vs box {scaled_scroll_rect:?}"
        );
    }

    /// #513 review round 8: content layout and the scroll limit used to
    /// each separately read the outer `rect`'s own height while the
    /// content clip read the border-inset one — at offset `0.0`, the
    /// first row's own top edge sat permanently under the border (never
    /// painted, since the clip excludes exactly that band); at max
    /// scroll, the content's true bottom edge could land short of (or
    /// past) the clip's own bottom boundary, permanently hiding whatever
    /// didn't fit. `apply_scroll_offsets` now shifts every `ScrollArea`'s
    /// content by the border width on top of its own scroll shift, and
    /// sizes the scroll limit to the border-inset viewport, so offset
    /// `0.0` aligns content's top with the clip's top and `max_offset`
    /// aligns content's bottom with the clip's bottom — the CSS
    /// padding-box convention the clip itself already assumed.
    #[test]
    fn scroll_area_content_aligns_with_the_border_inset_viewport_at_both_scroll_extremes() {
        let mut area = ScrollArea::new().class("h-48 w-80");
        for n in 1..=10 {
            let class = if n < 10 {
                "text-sm py-2 px-3 border-b"
            } else {
                "text-sm py-2 px-3"
            };
            area = area.child(CoreText::new(format!("Item {n:02}")).class(class));
        }
        let core = CoreMikui::new().child(area);
        let scroll_id = core.tree().get(core.tree().root()).unwrap().children[0];

        let theme = WgpuTheme::default();
        let hairline = theme.tokens.spacing.stroke_width_hairline;

        fn scroll_rect_and_viewport(
            out: &WalkOutput,
            scroll_id: NodeId,
            hairline: f32,
        ) -> (Rect, Rect) {
            let scroll_rect = out
                .layouts
                .iter()
                .find(|l| l.node == scroll_id)
                .expect("ScrollArea has a layout rect")
                .rect;
            (scroll_rect, scroll_rect.inset(Insets::all(hairline)))
        }

        // At offset 0.0: the first row's own top edge must start exactly
        // at the viewport's own top edge — not the outer box's — meaning
        // content's origin is shifted into the border-inset padding box,
        // not left flush with the border band (which must stay unpainted
        // underneath).
        let first_row_id = core.tree().get(scroll_id).unwrap().children[0];
        let at_start = walk_with_scroll_offsets(&core, &HashMap::new());
        let (_, viewport_at_start) = scroll_rect_and_viewport(&at_start, scroll_id, hairline);
        let first_row_rect = at_start
            .layouts
            .iter()
            .find(|l| l.node == first_row_id)
            .expect("the ScrollArea's first row must have its own layout entry")
            .rect;
        assert!(
            (first_row_rect.origin.y - viewport_at_start.origin.y).abs() < 0.1,
            "at offset 0.0, the first row must start flush with the \
             viewport's own top edge, not the outer border band: row {:?}, \
             viewport {:?}",
            first_row_rect,
            viewport_at_start
        );

        // At the real max offset: the last row's own (real, rendered)
        // bottom edge must reach exactly the viewport's own bottom edge,
        // not fall short of it (bug 1's "permanently hidden edge
        // content") nor overshoot past it. Read straight from
        // `at_end.layouts` — not recomputed from `content_len`/
        // `clamped_offset` via the same formula `apply_scroll_offsets`
        // itself uses, which would only prove the test and the
        // production code agree with each other, not that either
        // matches what actually got laid out.
        let mut offsets = HashMap::new();
        offsets.insert(scroll_id, f32::MAX);
        let at_end = walk_with_scroll_offsets(&core, &offsets);
        let (_, viewport_at_end) = scroll_rect_and_viewport(&at_end, scroll_id, hairline);
        let clamped_offset = at_end
            .scroll_offsets
            .get(&scroll_id)
            .copied()
            .expect("a live ScrollArea must report its clamped offset");
        assert!(
            clamped_offset > 0.0,
            "fixture precondition: the content must actually overflow the \
             box for this to be a meaningful regression test"
        );
        let last_row_id = *core.tree().get(scroll_id).unwrap().children.last().unwrap();
        let last_row_rect = at_end
            .layouts
            .iter()
            .find(|l| l.node == last_row_id)
            .expect("the ScrollArea's last row must have its own layout entry")
            .rect;
        assert!(
            (last_row_rect.height_end() - viewport_at_end.height_end()).abs() < 0.1,
            "at max scroll, the last row's own real bottom edge must reach \
             exactly the viewport's bottom edge: row {:?}, viewport {:?}",
            last_row_rect,
            viewport_at_end
        );
    }

    /// #328: `NodeKind::ScrollArea` paints the promoted scrollbar chrome
    /// (via `components::scroll_area`/`scrollbar`, #194) and clamps its
    /// own box to an explicit `h-16`, while every child still renders in
    /// full even though its final position lands past that box's own
    /// bottom edge — the "visible overflow, never overlap" contract
    /// issue #328 asks for, now reachable through the shared contract
    /// instead of only `mikui-graphics`'s own wgpu-local widget.
    #[test]
    fn scroll_area_paints_scrollbar_chrome_and_lets_overflowing_children_draw_past_its_box() {
        let core = CoreMikui::new().child(
            ScrollArea::new().class("h-16").child(
                View::new()
                    .child(CoreText::new("line one"))
                    .child(CoreText::new("line two"))
                    .child(CoreText::new("line three"))
                    .child(CoreText::new("line four"))
                    .child(CoreText::new("line five")),
            ),
        );
        let scroll_id = core.tree().get(core.tree().root()).unwrap().children[0];
        let out = walk(&core);

        let quads = out
            .scene
            .primitives
            .iter()
            .filter(|p| matches!(p, Primitive::Quad(_)))
            .count();
        // #505: every `ScrollArea` now also paints its own rounded
        // border/background container chrome before the clip/children —
        // a Quad without Slug, and a VectorPath pair with Slug. The
        // transparent track stays a Quad in both lanes; the visible thumb
        // follows the same feature gate as the container.
        #[cfg(feature = "slug")]
        let expected_quads = 1;
        #[cfg(not(feature = "slug"))]
        let expected_quads = 3;
        assert_eq!(
            quads, expected_quads,
            "scroll area retains its transparent track Quad; thumb and container follow the feature lane"
        );

        let texts = text_primitives(&out.scene);
        assert_eq!(texts.len(), 5, "every child must still render");

        let scroll_layout = out
            .layouts
            .iter()
            .find(|l| l.node == scroll_id)
            .expect("ScrollArea must have its own layout entry");
        assert!(
            (scroll_layout.rect.size.height - 64.0).abs() < 0.01,
            "an explicit h-16 ScrollArea box must clamp to 64px regardless \
             of its children's combined height, got {}",
            scroll_layout.rect.size.height
        );

        let last_text_bottom = out
            .layouts
            .iter()
            .filter(|l| l.node != scroll_id)
            .map(|l| l.rect.height_end())
            .fold(0.0_f32, f32::max);
        assert!(
            last_text_bottom > scroll_layout.rect.height_end() + 0.01,
            "overflowing children must draw past the box's bottom edge \
             instead of being compressed to fit: last child bottom {} vs \
             box bottom {}",
            last_text_bottom,
            scroll_layout.rect.height_end()
        );
    }

    /// #513 review follow-up: the scrollbar thumb is a pill-shaped quad
    /// flush with the `ScrollArea` container's own right edge (#194) — at
    /// either scroll extreme, its own (smaller) pill rounding still poked
    /// past the #505 container's larger 8px corner rounding there.
    /// Checked at both extremes, since the reviewer noted the bottom one
    /// has the same issue as the top.
    ///
    /// #539: the margin that keeps the thumb clear of the corner was
    /// tightened from the full container `corner_radius` down to
    /// `corner_radius - track_width * 0.5` (the minimal margin the
    /// geometry actually needs — see `scroll_area_regions`'s doc
    /// comment), so a flat `thumb.y >= box.top + corner_radius` check no
    /// longer holds and would wrongly fail on the new, correctly-tighter
    /// margin. Checking the real invariant instead of a specific margin
    /// value: the thumb's own rounded corner is a circle of radius
    /// `track_width * 0.5`, and it must stay fully inside the container
    /// border's inner rounded corner — a circle of radius
    /// `corner_radius - hairline_border_width` sharing the exact same
    /// center as the container's outer corner (inset by the border width
    /// in both x and y cancels out to the same center point). Circle A
    /// (center `a`, radius `r_a`) sits fully inside circle B (center `b`,
    /// radius `r_b`) iff `dist(a, b) + r_a <= r_b`.
    #[test]
    fn scrollbar_thumb_stays_clear_of_the_rounded_container_corners_at_both_scroll_extremes() {
        fn thumb_quad(out: &WalkOutput, theme: &WgpuTheme) -> Quad {
            out.scene
                .primitives
                .iter()
                .find_map(|p| match p {
                    // #1240: `card_border` is now the `border` token, so the
                    // container's own rounded border ring matches by colour
                    // too; only the track-wide thumb is the one wanted.
                    Primitive::Quad(q)
                        if q.fill == theme.tokens.border
                            && q.rect.size.width <= SCROLLBAR_TRACK_WIDTH_PX + 0.01
                            && q.corner_radii != CornerRadii::all(0.0) =>
                    {
                        Some(*q)
                    }
                    #[cfg(feature = "slug")]
                    Primitive::VectorPath(path)
                        if path.fill_color == Some(theme.tokens.border)
                            && path.path.bounds.width() <= SCROLLBAR_TRACK_WIDTH_PX + 0.01 =>
                    {
                        Some(Quad {
                            rect: Rect::new(
                                Point::new(path.origin_px[0], path.origin_px[1]),
                                Size::new(path.path.bounds.width(), path.path.bounds.height()),
                            ),
                            fill: theme.tokens.border,
                            corner_radii: CornerRadii::all(match path.path.commands[0] {
                                mikui_vector::PathCommand::MoveTo(point) => point.x,
                                _ => panic!("thumb starts at its rounded tangent"),
                            }),
                            stroke: None,
                        })
                    }
                    _ => None,
                })
                .expect("a scrollable ScrollArea must paint a thumb")
        }

        fn assert_corner_circle_contained(
            thumb_corner_center: Point,
            container_corner_center: Point,
            inner_radius: f32,
            thumb_radius: f32,
            label: &str,
        ) {
            let dist = ((thumb_corner_center.x - container_corner_center.x).powi(2)
                + (thumb_corner_center.y - container_corner_center.y).powi(2))
            .sqrt();
            assert!(
                dist + thumb_radius <= inner_radius + 0.01,
                "at the {label} scroll extreme the thumb's own rounded corner \
                 (center {thumb_corner_center:?}, radius {thumb_radius}) must stay \
                 fully inside the container's inner rounded corner (center \
                 {container_corner_center:?}, radius {inner_radius}): got \
                 dist {dist} + thumb_radius {thumb_radius} = {}",
                dist + thumb_radius
            );
        }

        let fixture = || {
            CoreMikui::new().child(
                ScrollArea::new().class("h-16").child(
                    View::new()
                        .child(CoreText::new("line one"))
                        .child(CoreText::new("line two"))
                        .child(CoreText::new("line three"))
                        .child(CoreText::new("line four"))
                        .child(CoreText::new("line five")),
                ),
            )
        };
        let theme = WgpuTheme::default();
        let corner_radius = theme.scroll_area_container().corner_radius;
        assert!(
            corner_radius > 0.0,
            "precondition: the container style itself must carry a nonzero radius"
        );
        let hairline = theme.tokens.spacing.stroke_width_hairline;
        let inner_radius = (corner_radius - hairline).max(0.0);
        let thumb_radius = SCROLLBAR_TRACK_WIDTH_PX * 0.5;

        let core_top = fixture();
        let scroll_id = core_top
            .tree()
            .get(core_top.tree().root())
            .unwrap()
            .children[0];
        let out_top = walk(&core_top);
        let scroll_rect = out_top
            .layouts
            .iter()
            .find(|l| l.node == scroll_id)
            .expect("ScrollArea has a layout rect")
            .rect;
        let thumb_top = thumb_quad(&out_top, &theme);
        let top_right_corner_center = Point::new(
            scroll_rect.width_end() - corner_radius,
            scroll_rect.origin.y + corner_radius,
        );
        let thumb_top_corner_center = Point::new(
            thumb_top.rect.width_end() - thumb_radius,
            thumb_top.rect.origin.y + thumb_radius,
        );
        assert_corner_circle_contained(
            thumb_top_corner_center,
            top_right_corner_center,
            inner_radius,
            thumb_radius,
            "top",
        );

        let core_bottom = fixture();
        let scroll_id_bottom = core_bottom
            .tree()
            .get(core_bottom.tree().root())
            .unwrap()
            .children[0];
        let mut offsets = HashMap::new();
        offsets.insert(scroll_id_bottom, 10_000.0);
        let out_bottom = walk_with_scroll_offsets(&core_bottom, &offsets);
        let thumb_bottom = thumb_quad(&out_bottom, &theme);
        let bottom_right_corner_center = Point::new(
            scroll_rect.width_end() - corner_radius,
            scroll_rect.height_end() - corner_radius,
        );
        let thumb_bottom_corner_center = Point::new(
            thumb_bottom.rect.width_end() - thumb_radius,
            thumb_bottom.rect.height_end() - thumb_radius,
        );
        assert_corner_circle_contained(
            thumb_bottom_corner_center,
            bottom_right_corner_center,
            inner_radius,
            thumb_radius,
            "bottom",
        );
    }

    /// #536 finding 1: a `w-80 h-6` `ScrollArea`'s 22px content viewport
    /// (24px minus the 1px hairline border on each side) is shorter than
    /// this crate's own 24px `min_thumb_len` default — the bug this round
    /// found zeroed the corner-clearance margin outright whenever that
    /// happened, regardless of `corner_radius`, letting the compact
    /// thumb cover a point like (315.5, 1.5), inside the container's own
    /// rounded border band. The fix shrinks the thumb below
    /// `min_thumb_len` instead, preserving real corner clearance.
    ///
    /// Containment is checked by sampling points all the way around the
    /// thumb's own rendered rounded corner against [`rect_contains_rounded`]
    /// (the same point-in-rounded-rect test real hit-testing uses) —
    /// not a simplified circle-in-circle distance check: once the margin
    /// is more than the bare *minimal* amount (as #536's own fix
    /// intentionally allows, trading a little travel for safety margin
    /// via a conservative lower-bound estimate — see `scroll_area.rs`'s
    /// own margin derivation), the thumb's corner center sits past the
    /// container's own corner center, which a plain distance check would
    /// wrongly flag even though every point on that corner is still
    /// provably inside the real rounded-rect boundary.
    #[test]
    fn compact_height_scroll_area_scrollbar_thumb_still_clears_rounded_corners() {
        use crate::types::rect_contains_rounded;

        fn thumb_quad(out: &WalkOutput, theme: &WgpuTheme) -> Quad {
            out.scene
                .primitives
                .iter()
                .find_map(|p| match p {
                    // #1240: `card_border` is now the `border` token, so the
                    // container's own rounded border ring matches by colour
                    // too; only the track-wide thumb is the one wanted.
                    Primitive::Quad(q)
                        if q.fill == theme.tokens.border
                            && q.rect.size.width <= SCROLLBAR_TRACK_WIDTH_PX + 0.01
                            && q.corner_radii != CornerRadii::all(0.0) =>
                    {
                        Some(*q)
                    }
                    #[cfg(feature = "slug")]
                    Primitive::VectorPath(path)
                        if path.fill_color == Some(theme.tokens.border)
                            && path.path.bounds.width() <= SCROLLBAR_TRACK_WIDTH_PX + 0.01 =>
                    {
                        Some(Quad {
                            rect: Rect::new(
                                Point::new(path.origin_px[0], path.origin_px[1]),
                                Size::new(path.path.bounds.width(), path.path.bounds.height()),
                            ),
                            fill: theme.tokens.border,
                            corner_radii: CornerRadii::all(match path.path.commands[0] {
                                mikui_vector::PathCommand::MoveTo(point) => point.x,
                                _ => panic!("thumb starts at its rounded tangent"),
                            }),
                            stroke: None,
                        })
                    }
                    _ => None,
                })
                .expect("a scrollable ScrollArea must paint a thumb")
        }

        fn assert_thumb_corner_clears_inner_boundary(
            inner_rect: Rect,
            inner_radius: f32,
            thumb_rect: Rect,
            thumb_radius: f32,
            at_top: bool,
            label: &str,
        ) {
            let corner_center = if at_top {
                Point::new(
                    thumb_rect.width_end() - thumb_radius,
                    thumb_rect.origin.y + thumb_radius,
                )
            } else {
                Point::new(
                    thumb_rect.width_end() - thumb_radius,
                    thumb_rect.height_end() - thumb_radius,
                )
            };
            let samples = 400;
            for i in 0..samples {
                let theta = i as f32 / samples as f32 * std::f32::consts::TAU;
                let point = Point::new(
                    corner_center.x + thumb_radius * theta.cos(),
                    corner_center.y + thumb_radius * theta.sin(),
                );
                assert!(
                    rect_contains_rounded(inner_rect, CornerRadii::all(inner_radius), point),
                    "at the {label} scroll extreme the thumb's own rounded \
                     corner pokes outside the container's inner rounded \
                     boundary at sampled point {point:?} (corner circle \
                     center {corner_center:?}, thumb radius {thumb_radius}, \
                     inner radius {inner_radius}, inner rect {inner_rect:?})"
                );
            }
        }

        let fixture = || {
            CoreMikui::new().child(
                ScrollArea::new().class("w-80 h-6").child(
                    View::new()
                        .child(CoreText::new("line one"))
                        .child(CoreText::new("line two"))
                        .child(CoreText::new("line three"))
                        .child(CoreText::new("line four"))
                        .child(CoreText::new("line five")),
                ),
            )
        };
        let theme = WgpuTheme::default();
        let corner_radius = theme.scroll_area_container().corner_radius;
        let hairline = theme.tokens.spacing.stroke_width_hairline;
        let inner_radius = (corner_radius - hairline).max(0.0);

        let core_top = fixture();
        let scroll_id = core_top
            .tree()
            .get(core_top.tree().root())
            .unwrap()
            .children[0];
        let out_top = walk(&core_top);
        let scroll_rect = out_top
            .layouts
            .iter()
            .find(|l| l.node == scroll_id)
            .expect("ScrollArea has a layout rect")
            .rect;
        assert!(
            (scroll_rect.size.height - 24.0).abs() < 0.01,
            "precondition: h-6 must lay out at 24px, got {}",
            scroll_rect.size.height
        );
        let inner_rect = scroll_rect.inset(Insets::all(hairline));
        let thumb_top = thumb_quad(&out_top, &theme);
        assert!(
            thumb_top.rect.size.height < 24.0 - 2.0 * hairline,
            "precondition: the thumb must actually be shorter than the full \
             viewport, or this test isn't exercising a scrollable ScrollArea \
             at all: {thumb_top:?}"
        );
        let thumb_radius_top = SCROLLBAR_TRACK_WIDTH_PX.min(thumb_top.rect.size.height) * 0.5;
        assert_thumb_corner_clears_inner_boundary(
            inner_rect,
            inner_radius,
            thumb_top.rect,
            thumb_radius_top,
            true,
            "top",
        );

        let core_bottom = fixture();
        let scroll_id_bottom = core_bottom
            .tree()
            .get(core_bottom.tree().root())
            .unwrap()
            .children[0];
        let mut offsets = HashMap::new();
        offsets.insert(scroll_id_bottom, 10_000.0);
        let out_bottom = walk_with_scroll_offsets(&core_bottom, &offsets);
        let thumb_bottom = thumb_quad(&out_bottom, &theme);
        let thumb_radius_bottom = SCROLLBAR_TRACK_WIDTH_PX.min(thumb_bottom.rect.size.height) * 0.5;
        assert_thumb_corner_clears_inner_boundary(
            inner_rect,
            inner_radius,
            thumb_bottom.rect,
            thumb_radius_bottom,
            false,
            "bottom",
        );
    }

    /// Same as [`walk`], but with a live scroll-offset map — the shape
    /// `WgpuApp` feeds through [`WalkOptions::scroll_offsets`] once wheel
    /// input is wired to a `ScrollArea` (#328).
    fn walk_with_scroll_offsets(
        core: &CoreMikui,
        scroll_offsets: &HashMap<NodeId, f32>,
    ) -> WalkOutput {
        let registry = WgpuRendererRegistry::with_defaults();
        let text_system = BitmapTextSystem::new();
        let options = WalkOptions {
            viewport: Size::new(800.0, 600.0),
            theme: WgpuTheme::default(),
            text_system: &text_system,
            slug_font_id: None,
            slug_font_id_bold: None,
            slug_font_id_medium: None,
            caret_visible: true,
            focus_ring_fade_delta: 1.0,
            scroll_offsets,
            hovered_node: None,
            armed_node: None,
            focused_node: None,
            root_backdrop: None,
            blend_space: BlendSpace::Linear,
        };
        walk_app_tree(core.tree(), &registry, &options).expect("walk")
    }

    /// #341 regression: a `ScrollArea.h-16` (64px) whose one child is a
    /// `View.h-16` (also 64px, clamped) must still register as scrollable
    /// when that `View`'s *own* children overflow past its 64px box
    /// (#328's overflow-not-overlap contract) — measuring only the
    /// `ScrollArea`'s immediate child's clamped box reports a content
    /// length of 64px, the same as the viewport, so nothing is ever
    /// scrollable even though the real content extends much further.
    #[test]
    fn scroll_offset_sees_overflow_nested_past_an_immediate_childs_clamped_box() {
        let core = CoreMikui::new().child(
            ScrollArea::new().class("h-16").child(
                View::new()
                    .class("h-16")
                    .child(CoreText::new("line one"))
                    .child(CoreText::new("line two"))
                    .child(CoreText::new("line three"))
                    .child(CoreText::new("line four"))
                    .child(CoreText::new("line five")),
            ),
        );
        let scroll_id = core.tree().get(core.tree().root()).unwrap().children[0];
        let inner_view_id = core.tree().get(scroll_id).unwrap().children[0];

        // Sanity: the inner View really is clamped to 64px while its own
        // text content is naturally much taller — otherwise this test
        // isn't exercising the nested-overflow case at all.
        let unscrolled = walk(&core);
        let inner_view_rect = unscrolled
            .layouts
            .iter()
            .find(|l| l.node == inner_view_id)
            .unwrap()
            .rect;
        assert!(
            (inner_view_rect.size.height - 64.0).abs() < 0.01,
            "the inner View must itself be clamped to 64px, got {}",
            inner_view_rect.size.height
        );
        let last_text_bottom = unscrolled
            .layouts
            .iter()
            .filter(|l| l.node != scroll_id && l.node != inner_view_id)
            .map(|l| l.rect.height_end())
            .fold(0.0_f32, f32::max);
        assert!(
            last_text_bottom > inner_view_rect.height_end() + 0.01,
            "the inner View's own text must overflow past its 64px box, \
             got last text bottom {} vs View bottom {}",
            last_text_bottom,
            inner_view_rect.height_end()
        );

        // A small, well-within-range scroll request must actually move
        // content — if the bug were present, `content_len` would read as
        // 64px (the immediate child's own clamped box), `max_offset`
        // would clamp to `(64 - 64).max(0.0) == 0`, and this would stay
        // at 0 regardless of the requested offset.
        let scroll_offsets = HashMap::from([(scroll_id, 10.0)]);
        let scrolled = walk_with_scroll_offsets(&core, &scroll_offsets);
        let scrolled_text_top = scrolled
            .layouts
            .iter()
            .filter(|l| l.node != scroll_id && l.node != inner_view_id)
            .map(|l| l.rect.origin.y)
            .fold(f32::MAX, f32::min);
        let unscrolled_text_top = unscrolled
            .layouts
            .iter()
            .filter(|l| l.node != scroll_id && l.node != inner_view_id)
            .map(|l| l.rect.origin.y)
            .fold(f32::MAX, f32::min);
        assert!(
            (unscrolled_text_top - scrolled_text_top - 10.0).abs() < 0.01,
            "a 10px scroll request within the real (nested) overflow must \
             move content by 10px, not clamp to zero: unscrolled top {} \
             scrolled top {}",
            unscrolled_text_top,
            scrolled_text_top
        );
    }

    /// #341 round 2 regression: two nested `ScrollArea`s, both scrolled in
    /// the same frame, must produce the same clamped offset for the outer
    /// one regardless of which order `apply_scroll_offsets` happens to
    /// visit them in (it iterates a `HashMap`, so the order is not
    /// guaranteed). Before the fix, the inner `ScrollArea`'s `translate`
    /// could run before the outer one's `content_len` was measured,
    /// silently shrinking the outer's apparent content by the inner's own
    /// offset and producing a smaller (wrong) clamp whenever that order
    /// happened to occur.
    #[test]
    fn nested_scroll_areas_clamp_the_outer_offset_deterministically() {
        let build_core = || {
            CoreMikui::new().child(
                ScrollArea::new().class("h-16").child(
                    ScrollArea::new()
                        .class("h-16")
                        .child(CoreText::new("line one"))
                        .child(CoreText::new("line two"))
                        .child(CoreText::new("line three"))
                        .child(CoreText::new("line four"))
                        .child(CoreText::new("line five")),
                ),
            )
        };
        let sample_core = build_core();
        let outer_id = sample_core
            .tree()
            .get(sample_core.tree().root())
            .unwrap()
            .children[0];
        let inner_id = sample_core.tree().get(outer_id).unwrap().children[0];

        // Fresh `HashMap`s (not the same instance reused) so each run gets
        // its own randomized hasher state — and therefore, absent the fix,
        // a real chance of a different iteration order — rather than
        // coincidentally repeating the same order every time.
        let mut outer_clamped: Vec<f32> = Vec::new();
        for _ in 0..8 {
            let core = build_core();
            let scroll_offsets = HashMap::from([(outer_id, 50.0_f32), (inner_id, 50.0_f32)]);
            let out = walk_with_scroll_offsets(&core, &scroll_offsets);
            outer_clamped.push(*out.scroll_offsets.get(&outer_id).expect("outer entry"));
        }

        let first = outer_clamped[0];
        assert!(
            first > 0.0,
            "the outer ScrollArea's real (nested) content must be scrollable, \
             not clamp to zero: got {first}"
        );
        for (i, &value) in outer_clamped.iter().enumerate() {
            assert!(
                (value - first).abs() < 0.01,
                "the outer ScrollArea's clamped offset must be the same every \
                 run regardless of HashMap iteration order: run 0 got {first}, \
                 run {i} got {value}"
            );
        }
    }

    /// #341 round 3 regression: `render_scroll_area` used to re-derive its
    /// own `content_len` from already-translated descendant rects, adding
    /// back only *its own* clamped offset to undo the shift. A descendant
    /// nested behind an *inner* `ScrollArea` that is also scrolled has
    /// already been shifted by that inner offset too, so only one of the
    /// two shifts got undone — undercounting the outer ScrollArea's real
    /// content and, once the undercount is large enough, silently
    /// dropping its scrollbar.
    ///
    /// The outer box here is deliberately taller (`h-32`, 128px) than the
    /// inner one (`h-16`, 64px, not `flex-1`, so it keeps its own explicit
    /// height rather than growing to fill the outer) specifically so the
    /// buggy value floors out at a clearly-dominant 128 (the fold's own
    /// `own_rect.size.height` floor) rather than landing on a delicate
    /// exact-cancellation boundary — the assertion below doesn't depend on
    /// matching an exact pixel value, just on the outer's track actually
    /// existing at its own full height (less the #513 corner-radius margin
    /// its drawn track is now vertically inset by, see that fix's own call
    /// site).
    #[test]
    fn nested_scroll_area_scrollbar_is_not_hidden_by_an_inner_scroll_offset() {
        let core = CoreMikui::new().child(
            ScrollArea::new().class("h-32").child(
                ScrollArea::new()
                    .class("h-16")
                    .child(CoreText::new("line one"))
                    .child(CoreText::new("line two"))
                    .child(CoreText::new("line three"))
                    .child(CoreText::new("line four"))
                    .child(CoreText::new("line five"))
                    .child(CoreText::new("line six"))
                    .child(CoreText::new("line seven"))
                    .child(CoreText::new("line eight"))
                    .child(CoreText::new("line nine"))
                    .child(CoreText::new("line ten")),
            ),
        );
        let outer_id = core.tree().get(core.tree().root()).unwrap().children[0];
        let inner_id = core.tree().get(outer_id).unwrap().children[0];

        let outer_rect = walk(&core)
            .layouts
            .iter()
            .find(|l| l.node == outer_id)
            .expect("outer layout")
            .rect;

        // Scroll only the inner ScrollArea, all the way to its own real
        // max offset (a huge raw request clamps there) — the outer is
        // left unscrolled (offset 0), isolating the inner's own shift as
        // the sole source of any undercount in the outer's measurement.
        let scroll_offsets = HashMap::from([(inner_id, 1_000_000.0_f32)]);
        let out = walk_with_scroll_offsets(&core, &scroll_offsets);

        // #513 review follow-up: the track is drawn against a vertically
        // inset viewport (margined on both ends, so the thumb never pokes
        // past a rounded corner) — its painted height is shorter than the
        // box's own, not equal to it. #539: the margin is
        // `corner_radius - SCROLLBAR_TRACK_WIDTH_PX * 0.5` against the
        // *border-inset* viewport (`scroll_area.rs`'s `scroll_area_regions`
        // doc comment has the geometry), not the full container
        // `corner_radius` against the outer box — but the border-inset
        // subtracted from the viewport and added back to its corner radius
        // cancel exactly, leaving `outer - 2*corner_radius +
        // SCROLLBAR_TRACK_WIDTH_PX` regardless of border width.
        let corner_radius = WgpuTheme::default().scroll_area_container().corner_radius;
        let expected_track_height =
            outer_rect.size.height - corner_radius * 2.0 + SCROLLBAR_TRACK_WIDTH_PX;
        let outer_track_exists = out.scene.primitives.iter().any(|p| {
            matches!(p, Primitive::Quad(q) if
                (q.rect.size.width - SCROLLBAR_TRACK_WIDTH_PX).abs() < 0.5
                    && (q.rect.size.height - expected_track_height).abs() < 0.5)
        });
        assert!(
            outer_track_exists,
            "the outer ScrollArea must still paint its own scrollbar track \
             (its real content length, read from the untranslated layout \
             `apply_scroll_offsets` already measured, must stay well past \
             its own {}px box) even though the inner ScrollArea beneath it \
             is scrolled to its own maximum offset",
            outer_rect.size.height
        );
    }

    /// #328: a live scroll offset must move both a descendant's own rect
    /// (what gets painted) and its hit-test entry (what a click resolves
    /// against) by the same clamped amount — if these ever disagreed, a
    /// scrolled button would render in one place and only be clickable
    /// in another.
    ///
    /// Only two lines precede the button (#349 follow-up): with the
    /// original four, the button's top already sat past the box's bottom
    /// edge even unscrolled, so — now that hit-test rects are clipped the
    /// same way painted primitives are — it would register no hit entry
    /// at all in either scroll state, and this test couldn't isolate
    /// "does the offset propagate" from "is the entry visible at all".
    /// Two lines keep the button's top inside the box at both offsets
    /// tested below, so only its bottom edge is ever clipped — that
    /// doesn't move `rect.origin`, which is all this test compares.
    #[test]
    fn scroll_offset_shifts_a_descendants_rect_and_hit_entry_together() {
        let action = std::cell::Cell::new(0u32);
        let core = CoreMikui::new().child(
            ScrollArea::new().class("h-16").child(
                View::new()
                    .child(CoreText::new("line one"))
                    .child(CoreText::new("line two"))
                    .child(Button::new("Scrolled")),
            ),
        );
        let scroll_id = core.tree().get(core.tree().root()).unwrap().children[0];

        let unscrolled = walk(&core);
        // Within the clamp range but small enough that the button's top
        // stays inside the box both before and after scrolling (see the
        // doc comment above) — the clamp itself is covered by the
        // box-height test above; this one isolates "does the offset
        // propagate at all" from "is the clamp exact".
        let scroll_offsets = HashMap::from([(scroll_id, 5.0)]);
        let scrolled = walk_with_scroll_offsets(&core, &scroll_offsets);
        let _ = action; // not fired; this test only checks position agreement.

        // The ScrollArea's own box never moves.
        let scroll_rect_before = unscrolled
            .layouts
            .iter()
            .find(|l| l.node == scroll_id)
            .unwrap()
            .rect;
        let scroll_rect_after = scrolled
            .layouts
            .iter()
            .find(|l| l.node == scroll_id)
            .unwrap()
            .rect;
        assert_eq!(
            scroll_rect_before, scroll_rect_after,
            "the ScrollArea's own box must not move when its content scrolls"
        );

        // Every descendant's rect must have moved up by exactly 5px.
        for layout_before in unscrolled.layouts.iter().filter(|l| l.node != scroll_id) {
            let layout_after = scrolled
                .layouts
                .iter()
                .find(|l| l.node == layout_before.node)
                .expect("every descendant must still have a layout entry once scrolled");
            assert!(
                (layout_after.rect.origin.y - (layout_before.rect.origin.y - 5.0)).abs() < 0.01,
                "descendant must move up by exactly the scroll offset: before {} after {}",
                layout_before.rect.origin.y,
                layout_after.rect.origin.y
            );
        }

        // The hit-test entry for the button must have moved by the same
        // amount as its own rect, not stayed behind at the pre-scroll
        // position.
        let hit_before = unscrolled.hit_tests[0].clone();
        let hit_after = scrolled.hit_tests[0].clone();
        assert!(
            (hit_after.rect.origin.y - (hit_before.rect.origin.y - 5.0)).abs() < 0.01,
            "hit-test rect must move with the scrolled content: before {} after {}",
            hit_before.rect.origin.y,
            hit_after.rect.origin.y
        );
    }

    /// #349 (review follow-up to #336): a control fully scrolled past its
    /// `ScrollArea`'s own box paints nothing there (`render_scroll_area`'s
    /// `PushClip`/`PopClip` bracket already proved that) — it must not be
    /// *hit-testable* there either. Before this fix, `render_button` always
    /// pushed the button's full, unclipped rect into `hits` regardless of
    /// any active clip, so a click at the button's original (now-invisible)
    /// position still armed it.
    #[test]
    fn a_control_fully_scrolled_out_of_view_receives_no_hit_at_its_original_rect() {
        use crate::types::Point;

        let core = CoreMikui::new().child(
            ScrollArea::new().class("h-16").child(
                View::new()
                    .child(CoreText::new("line one"))
                    .child(CoreText::new("line two"))
                    .child(CoreText::new("line three"))
                    .child(CoreText::new("line four"))
                    .child(Button::new("Hidden").on_press(|| {})),
            ),
        );
        let scroll_id = core.tree().get(core.tree().root()).unwrap().children[0];
        let view_id = core.tree().get(scroll_id).unwrap().children[0];
        let button_id = *core.tree().get(view_id).unwrap().children.last().unwrap();

        // Unscrolled: four lines of text (80px) already exceed the 64px
        // box, so the button starts entirely past its bottom edge before
        // any scroll offset is even applied.
        let out = walk(&core);
        let button_rect = out
            .layouts
            .iter()
            .find(|l| l.node == button_id)
            .expect(
                "the button must still have a layout entry — #328's \
                     overflow-not-overlap contract keeps layout unclipped",
            )
            .rect;
        assert!(
            button_rect.origin.y
                > out
                    .layouts
                    .iter()
                    .find(|l| l.node == scroll_id)
                    .unwrap()
                    .rect
                    .height_end(),
            "precondition: the button's own (unclipped) layout rect must \
             start past the ScrollArea's box, or this test cannot tell a \
             clipped hit-test from a visible one"
        );
        assert!(
            out.hit_tests.is_empty(),
            "a button entirely past its ScrollArea's own box must register \
             no hit-test entry at all"
        );

        // Reviewer's confirmed repro, restated directly: a press at the
        // button's original (unclipped) center must not resolve to it.
        let original_center = Point::new(
            button_rect.origin.x + button_rect.size.width / 2.0,
            button_rect.origin.y + button_rect.size.height / 2.0,
        );
        assert!(
            crate::pointer::hit_test(&out.hit_tests, original_center).is_none(),
            "a press at a fully-clipped control's original rect must miss"
        );
    }

    /// #349: nested `ScrollArea`s must intersect *every* ancestor clip, not
    /// just the innermost one — a descendant that's fully visible within
    /// its own immediate `ScrollArea` can still be scrolled out of an
    /// *outer* `ScrollArea`'s box once that outer one scrolls too. Scrolls
    /// both areas across a handful of offset combinations and checks the
    /// invariant that every surviving hit-test rect stays within the
    /// intersection of both boxes — never just the inner one.
    #[test]
    fn nested_scroll_areas_intersect_every_ancestor_clip_not_just_the_innermost() {
        let build_core = || {
            CoreMikui::new().child(
                ScrollArea::new().class("h-16").child(
                    View::new()
                        .child(
                            ScrollArea::new()
                                .class("h-16")
                                .child(Button::new("Nested").on_press(|| {})),
                        )
                        .child(CoreText::new("line one"))
                        .child(CoreText::new("line two"))
                        .child(CoreText::new("line three")),
                ),
            )
        };
        let sample = build_core();
        let outer_id = sample.tree().get(sample.tree().root()).unwrap().children[0];
        let view_id = sample.tree().get(outer_id).unwrap().children[0];
        let inner_id = sample.tree().get(view_id).unwrap().children[0];

        for outer_offset in [0.0_f32, 5.0, 10.0, 20.0] {
            let core = build_core();
            let scroll_offsets = HashMap::from([(outer_id, outer_offset), (inner_id, 0.0_f32)]);
            let out = walk_with_scroll_offsets(&core, &scroll_offsets);

            let outer_rect = out
                .layouts
                .iter()
                .find(|l| l.node == outer_id)
                .unwrap()
                .rect;
            let inner_rect = out
                .layouts
                .iter()
                .find(|l| l.node == inner_id)
                .unwrap()
                .rect;
            let bound_top = outer_rect.origin.y.max(inner_rect.origin.y);
            let bound_bottom = outer_rect.height_end().min(inner_rect.height_end());

            assert!(
                !out.hit_tests.is_empty(),
                "at outer offset {outer_offset}, the button is still at least \
                 partially within both boxes and must still register a hit — \
                 an empty list here would make the loop below pass vacuously"
            );
            for hit in &out.hit_tests {
                // #349 review round 3: `rect` stays the entry's own real,
                // unclipped size — only `clip_rect` narrows, so that's
                // what must stay within the intersection of both boxes.
                let clip_rect = hit
                    .clip_rect
                    .expect("every hit inside a ScrollArea must carry a clip_rect");
                assert!(
                    clip_rect.origin.y >= bound_top - 0.01
                        && clip_rect.height_end() <= bound_bottom + 0.01,
                    "at outer offset {outer_offset}, a surviving hit-test entry's \
                     clip_rect {clip_rect:?} must stay within the intersection of \
                     the outer box {outer_rect:?} and the inner box {inner_rect:?} \
                     ([{bound_top}, {bound_bottom}]), not just the inner one"
                );
            }
        }
    }

    /// #519: two nested `ScrollArea`s, each individually re-insetting its
    /// own hairline dividers against its own rounded corners
    /// (#513/#536) — but a divider painted by the *inner* box that
    /// already clears the *inner* box's own corner can still land inside
    /// the *outer* box's own corner band, since the inner box's whole
    /// position shifts along with the outer's own scroll (an inner
    /// `ScrollArea`'s box can extend past its ancestor's, the same as any
    /// other scrolled content can).
    ///
    /// Filed against round 9's `spans_full_width` gate in
    /// `reinset_hairline_dividers_to_rounded_corners` (removed by #536
    /// finding 2, two commits before this one): that gate required a
    /// divider to span its own `inner_rect`'s *exact* full width before
    /// trimming it at all. True for a divider painted by the *same*
    /// `ScrollArea` whose own pass is running — but never true for one
    /// painted by a nested inner `ScrollArea`, which is flush with the
    /// *inner* box's own (narrower-than-outer) width, so the outer box's
    /// pass always read `false` and silently no-op'd on every inner
    /// divider. #536 replaced that exact-width gate with an
    /// intersect-with-safe-bounds trim to fix an unrelated, non-nested
    /// case (a padded container's own narrower rows) — which, as a side
    /// effect neither finding's own tests exercised, also fixed this one:
    /// every `ScrollArea`'s pass still runs over its *entire* painted
    /// subtree (`ctx.scene.primitives[primitives_start..]`, captured
    /// before `walk_children`), so the outer box's pass sees the inner
    /// box's already inner-trimmed dividers too and re-trims them against
    /// its own rect/radius — composing correctly with no ancestor
    /// clip/radius stack needed, contrary to this issue's own "Fix"
    /// section (filed before #536 landed).
    ///
    /// This pins that composition down directly rather than relying on it
    /// as an unexercised side effect: two `h-48 w-80` (320×192)
    /// `ScrollArea`s, the inner one nested inside a `View` alongside a
    /// trailing sibling (so the outer box has real content of its own to
    /// scroll), outer scrolled to 6px and inner to 31px — chosen so the
    /// inner box's own top lands 5px *above* the outer box's own top, and
    /// a row divider sits exactly 7px below the inner box's own top
    /// (clearing its own ~7px radius) but only 2px below the *outer*
    /// box's own top, squarely inside its corner band.
    #[test]
    fn nested_scroll_area_divider_clearing_the_inner_top_corner_still_clears_the_outer_ones() {
        fn rows() -> ScrollArea {
            let mut area = ScrollArea::new().class("h-48 w-80");
            for n in 1..=10 {
                let class = if n < 10 {
                    "text-sm leading-normal py-2 px-3 border-b"
                } else {
                    "text-sm leading-normal py-2 px-3"
                };
                area = area.child(CoreText::new(format!("Item {n:02}")).class(class));
            }
            area
        }
        fn dividers_of(out: &WalkOutput, border_color: Color) -> Vec<Quad> {
            out.scene
                .primitives
                .iter()
                .filter_map(|p| match p {
                    Primitive::Quad(q)
                        if q.fill == border_color
                            && q.stroke.is_none()
                            && q.rect.size.height <= 1.5 =>
                    {
                        Some(*q)
                    }
                    _ => None,
                })
                .collect()
        }

        let core = CoreMikui::new().child(
            ScrollArea::new().class("h-48 w-80").child(
                View::new()
                    .child(rows())
                    .child(CoreText::new("Footer").class("h-12")),
            ),
        );
        let outer_id = core.tree().get(core.tree().root()).unwrap().children[0];
        let view_id = core.tree().get(outer_id).unwrap().children[0];
        let inner_id = core.tree().get(view_id).unwrap().children[0];

        let offsets = HashMap::from([(outer_id, 6.0_f32), (inner_id, 31.0_f32)]);
        let out = walk_with_scroll_offsets(&core, &offsets);
        let outer_rect = out
            .layouts
            .iter()
            .find(|l| l.node == outer_id)
            .unwrap()
            .rect;
        let inner_rect = out
            .layouts
            .iter()
            .find(|l| l.node == inner_id)
            .unwrap()
            .rect;

        let theme = WgpuTheme::default();
        let border_color = theme.tokens.border;
        let border_width = theme.scroll_area_container().stroke_width;
        let radius = (theme.scroll_area_container().corner_radius - border_width).max(0.0);
        let outer_viewport = outer_rect.inset(Insets::all(border_width));

        let near_top = *dividers_of(&out, border_color)
            .iter()
            .min_by(|a, b| a.rect.origin.y.partial_cmp(&b.rect.origin.y).unwrap())
            .expect("at least one divider painted");

        // Precondition 1: it clears the *inner* box's own corner — the
        // inner `ScrollArea`'s own pass must have left it untouched.
        let dist_from_inner_top = near_top.rect.origin.y - inner_rect.origin.y;
        assert!(
            dist_from_inner_top >= radius - 0.01,
            "precondition: the nearest-top divider must clear the inner \
             box's own {radius}px corner, or this test doesn't exercise \
             the #519 scenario at all: got {dist_from_inner_top}"
        );

        // Precondition 2: it still lands inside the *outer* box's own
        // corner band — the outer pass has real work to do here.
        let dist_from_outer_top = near_top.rect.origin.y - outer_viewport.origin.y;
        assert!(
            dist_from_outer_top < radius,
            "precondition: the divider must land inside the outer box's \
             own {radius}px corner band, or the outer pass has nothing \
             to trim here: got {dist_from_outer_top}"
        );

        // Precondition 3 (discriminates against round 9's dropped
        // `spans_full_width` gate): the *inner* `ScrollArea`'s own pass,
        // run with no outer box above it at all, leaves this same row's
        // divider at an inset that would genuinely bleed past the outer
        // box's rounded corner at this row's vertical position — proving
        // the outer pass has to do real work, not just confirming a
        // no-op already looked fine.
        let standalone_core = CoreMikui::new().child(rows());
        let standalone_id = standalone_core
            .tree()
            .get(standalone_core.tree().root())
            .unwrap()
            .children[0];
        let standalone_out = walk_with_scroll_offsets(
            &standalone_core,
            &HashMap::from([(standalone_id, 31.0_f32)]),
        );
        let standalone_rect = standalone_out
            .layouts
            .iter()
            .find(|l| l.node == standalone_id)
            .unwrap()
            .rect;
        let standalone_near_top = *dividers_of(&standalone_out, border_color)
            .iter()
            .min_by(|a, b| a.rect.origin.y.partial_cmp(&b.rect.origin.y).unwrap())
            .expect("standalone divider painted");
        let inner_only_inset = standalone_near_top.rect.origin.x - standalone_rect.origin.x;
        let would_be_point = Point::new(
            inner_rect.origin.x + inner_only_inset + 0.01,
            near_top.rect.origin.y + 0.01,
        );
        assert!(
            !crate::types::rect_contains_rounded(
                outer_viewport,
                CornerRadii::all(radius),
                would_be_point
            ),
            "precondition: the inner-only inset must genuinely bleed past \
             the outer box's rounded corner at {would_be_point:?}, or \
             this test can't tell a fixed outer pass from a no-op one"
        );

        // The real, composed result must clear the outer box's rounded
        // corner on both edges.
        for point in [
            Point::new(near_top.rect.origin.x + 0.01, near_top.rect.origin.y + 0.01),
            Point::new(
                near_top.rect.width_end() - 0.01,
                near_top.rect.origin.y + 0.01,
            ),
        ] {
            assert!(
                crate::types::rect_contains_rounded(
                    outer_viewport,
                    CornerRadii::all(radius),
                    point
                ),
                "the nested divider must clear the outer box's own \
                 rounded corner at {point:?}: divider {near_top:?}, outer \
                 viewport {outer_viewport:?}, radius {radius}"
            );
        }
    }

    /// #519 mirror of the test above: the bottom-corner case. Same
    /// `h-48 w-80` boxes, with a tall (`h-40`, 160px) empty `View` ahead
    /// of the inner `ScrollArea` inside the outer one (instead of a
    /// trailing sibling, so the inner box's own *bottom* is the edge that
    /// shifts relative to the outer box's), outer scrolled to 155px and
    /// inner to 121px — chosen the same way as the top case, mirrored:
    /// a row divider sits exactly 8px above the inner box's own bottom
    /// (clearing its own ~7px radius) but only 2px above the *outer*
    /// box's own bottom.
    #[test]
    fn nested_scroll_area_divider_clearing_the_inner_bottom_corner_still_clears_the_outer_ones() {
        fn rows() -> ScrollArea {
            let mut area = ScrollArea::new().class("h-48 w-80");
            for n in 1..=10 {
                let class = if n < 10 {
                    "text-sm leading-normal py-2 px-3 border-b"
                } else {
                    "text-sm leading-normal py-2 px-3"
                };
                area = area.child(CoreText::new(format!("Item {n:02}")).class(class));
            }
            area
        }
        fn dividers_of(out: &WalkOutput, border_color: Color) -> Vec<Quad> {
            out.scene
                .primitives
                .iter()
                .filter_map(|p| match p {
                    Primitive::Quad(q)
                        if q.fill == border_color
                            && q.stroke.is_none()
                            && q.rect.size.height <= 1.5 =>
                    {
                        Some(*q)
                    }
                    _ => None,
                })
                .collect()
        }

        let core = CoreMikui::new().child(
            ScrollArea::new()
                .class("h-48 w-80")
                .child(View::new().child(View::new().class("h-40")).child(rows())),
        );
        let outer_id = core.tree().get(core.tree().root()).unwrap().children[0];
        let view_id = core.tree().get(outer_id).unwrap().children[0];
        let inner_id = core.tree().get(view_id).unwrap().children[1];

        let offsets = HashMap::from([(outer_id, 155.0_f32), (inner_id, 121.0_f32)]);
        let out = walk_with_scroll_offsets(&core, &offsets);
        let outer_rect = out
            .layouts
            .iter()
            .find(|l| l.node == outer_id)
            .unwrap()
            .rect;
        let inner_rect = out
            .layouts
            .iter()
            .find(|l| l.node == inner_id)
            .unwrap()
            .rect;

        let theme = WgpuTheme::default();
        let border_color = theme.tokens.border;
        let border_width = theme.scroll_area_container().stroke_width;
        let radius = (theme.scroll_area_container().corner_radius - border_width).max(0.0);
        let outer_viewport = outer_rect.inset(Insets::all(border_width));

        // The closest-to-the-bottom divider that's still inside the outer
        // box at all — a row scrolled fully past the outer box's own
        // bottom (negative distance) is clipped away by the hard
        // rectangular scissor regardless of this function, so it's not
        // the row this test is about.
        let near_bottom = *dividers_of(&out, border_color)
            .iter()
            .filter(|q| outer_rect.height_end() - q.rect.height_end() >= 0.0)
            .min_by(|a, b| {
                (outer_rect.height_end() - a.rect.height_end())
                    .partial_cmp(&(outer_rect.height_end() - b.rect.height_end()))
                    .unwrap()
            })
            .expect("at least one on-screen divider painted");

        // Precondition 1: it clears the *inner* box's own corner.
        let dist_from_inner_bottom = inner_rect.height_end() - near_bottom.rect.height_end();
        assert!(
            dist_from_inner_bottom >= radius - 0.01,
            "precondition: the nearest-bottom divider must clear the \
             inner box's own {radius}px corner, or this test doesn't \
             exercise the #519 scenario at all: got {dist_from_inner_bottom}"
        );

        // Precondition 2: it still lands inside the *outer* box's own
        // corner band.
        let dist_from_outer_bottom = outer_viewport.height_end() - near_bottom.rect.height_end();
        assert!(
            dist_from_outer_bottom < radius,
            "precondition: the divider must land inside the outer box's \
             own {radius}px corner band, or the outer pass has nothing \
             to trim here: got {dist_from_outer_bottom}"
        );

        // Precondition 3 (same discriminator as the top-corner test): the
        // inner `ScrollArea`'s own pass, run standalone, leaves this same
        // row's divider at an inset that would genuinely bleed past the
        // outer box's rounded corner at this row's vertical position.
        let standalone_core = CoreMikui::new().child(rows());
        let standalone_id = standalone_core
            .tree()
            .get(standalone_core.tree().root())
            .unwrap()
            .children[0];
        let standalone_out = walk_with_scroll_offsets(
            &standalone_core,
            &HashMap::from([(standalone_id, 121.0_f32)]),
        );
        let standalone_rect = standalone_out
            .layouts
            .iter()
            .find(|l| l.node == standalone_id)
            .unwrap()
            .rect;
        let standalone_near_bottom = *dividers_of(&standalone_out, border_color)
            .iter()
            .filter(|q| standalone_rect.height_end() - q.rect.height_end() >= 0.0)
            .min_by(|a, b| {
                (standalone_rect.height_end() - a.rect.height_end())
                    .partial_cmp(&(standalone_rect.height_end() - b.rect.height_end()))
                    .unwrap()
            })
            .expect("standalone on-screen divider painted");
        let inner_only_inset = standalone_near_bottom.rect.origin.x - standalone_rect.origin.x;
        let would_be_point = Point::new(
            inner_rect.origin.x + inner_only_inset + 0.01,
            near_bottom.rect.origin.y + 0.01,
        );
        assert!(
            !crate::types::rect_contains_rounded(
                outer_viewport,
                CornerRadii::all(radius),
                would_be_point
            ),
            "precondition: the inner-only inset must genuinely bleed past \
             the outer box's rounded corner at {would_be_point:?}, or \
             this test can't tell a fixed outer pass from a no-op one"
        );

        // The real, composed result must clear the outer box's rounded
        // corner on both edges.
        for point in [
            Point::new(
                near_bottom.rect.origin.x + 0.01,
                near_bottom.rect.origin.y + 0.01,
            ),
            Point::new(
                near_bottom.rect.width_end() - 0.01,
                near_bottom.rect.origin.y + 0.01,
            ),
        ] {
            assert!(
                crate::types::rect_contains_rounded(
                    outer_viewport,
                    CornerRadii::all(radius),
                    point
                ),
                "the nested divider must clear the outer box's own \
                 rounded corner at {point:?}: divider {near_bottom:?}, \
                 outer viewport {outer_viewport:?}, radius {radius}"
            );
        }
    }

    /// #349 review round 3, deep-clip repro, reproduced through the full
    /// walker + `CoreMikui` pipeline (not just the isolated geometry in
    /// `pointer::tests`): two text lines (40px) plus a default button
    /// inside a `ScrollArea.h-12` (48px) — the button spans 40..76,
    /// leaving only an 8px band visible at its own (unclipped) top. A
    /// click at (1, 42), 2px into the button's real top-left corner
    /// (circle center (8, 48), distance² 85 against radius² 64), must
    /// miss — it's genuinely in that corner's chamfered sliver. An
    /// earlier (round 2) fix would have shrunk the tested rect to the
    /// clipped remainder (height 8), clamping the same corner's radius
    /// down to 4 (`min(width, 8) * 0.5`) purely as an artifact of how
    /// little survived the clip — wrongly admitting this click (center
    /// (4, 44), distance² 13 against the clamped radius² 16).
    #[test]
    fn a_deeply_clipped_controls_untouched_corner_keeps_its_real_radius() {
        use crate::types::Point;

        let core = CoreMikui::new().child(
            ScrollArea::new().class("h-12").child(
                View::new()
                    .child(CoreText::new("line one"))
                    .child(CoreText::new("line two"))
                    .child(Button::new("Deep").on_press(|| {})),
            ),
        );
        let out = walk(&core);

        let hit = out
            .hit_tests
            .first()
            .expect("the button's top sits inside the box; it must still register a hit");
        let in_real_corner_sliver = Point::new(hit.rect.origin.x + 1.0, hit.rect.origin.y + 2.0);
        assert!(
            crate::pointer::hit_test(&out.hit_tests, in_real_corner_sliver).is_none(),
            "a click in the real top-left corner's chamfered sliver must \
             miss, not fall through a radius clamped to the clip's short \
             remaining band: clicked {in_real_corner_sliver:?}, rect {:?}",
            hit.rect
        );
    }

    /// #349 review round 3, shallow-clip repro, reproduced through the
    /// full walker + `CoreMikui` pipeline: two text lines plus a default
    /// button inside a `ScrollArea.h-16` (64px), scrolled by 11px (well
    /// short of the 12px max) — the button now spans 29..65, just 1px
    /// past the box's bottom edge. A click at (0.5, 63.5), 0.5px inside
    /// the clip boundary but still 1.5px shy of it relative to the
    /// button's real bottom (circle center (8, 57), distance² 98.5
    /// against radius² 64), must miss — it's genuinely in that corner's
    /// chamfered sliver, barely-clipped or not. An earlier (round 2) fix
    /// zeroed the bottom corners' radii outright once any part of that
    /// edge was clipped, wrongly admitting this click.
    #[test]
    fn a_barely_clipped_controls_real_corner_sliver_still_misses() {
        use crate::types::Point;

        let core = CoreMikui::new().child(
            ScrollArea::new().class("h-16").child(
                View::new()
                    .child(CoreText::new("line one"))
                    .child(CoreText::new("line two"))
                    .child(Button::new("Barely clipped").on_press(|| {})),
            ),
        );
        let scroll_id = core.tree().get(core.tree().root()).unwrap().children[0];
        let scroll_offsets = HashMap::from([(scroll_id, 11.0_f32)]);
        let out = walk_with_scroll_offsets(&core, &scroll_offsets);

        let hit = out
            .hit_tests
            .first()
            .expect("the button's top sits inside the box; it must still register a hit");
        let near_clip_edge_in_real_sliver = Point::new(hit.rect.origin.x + 0.5, 63.5);
        assert!(
            crate::pointer::hit_test(&out.hit_tests, near_clip_edge_in_real_sliver).is_none(),
            "a click in the real bottom-left corner's chamfered sliver must \
             miss even though the control is barely clipped there: clicked \
             {near_clip_edge_in_real_sliver:?}, rect {:?}",
            hit.rect
        );
    }

    /// #349 review round 3: `render_scroll_area`'s hit-test clip filter
    /// must leave a clipped entry's own `rect`/`corner_radii` completely
    /// untouched — always the silhouette's real, full-size shape — and
    /// record the box as a separate `clip_rect` instead. Two earlier
    /// attempts both shrank `rect` itself to the clip intersection before
    /// testing against it, and `rect_contains_rounded`'s own
    /// corner-radius clamp (`max_r = min(rect.width, rect.height) * 0.5`)
    /// is defined relative to whatever rect it's handed — so testing the
    /// *shrunk* rect was the wrong shape no matter how `corner_radii` got
    /// adjusted to compensate (round 2's per-corner zeroing still left a
    /// barely-clipped corner's real sliver exposed, and a deep clip would
    /// have shrunk even an untouched corner's radius as a pure artifact
    /// of how little height was left to clamp against). See
    /// `pointer::tests::hit_test_rejects_a_barely_clipped_controls_real_corner_sliver`
    /// and
    /// `pointer::tests::hit_test_does_not_shrink_an_untouched_corners_radius_by_the_clips_remaining_band`
    /// for the two reviewer repros isolated at the geometry level; this
    /// test proves the walker side actually produces that shape.
    #[test]
    fn render_scroll_area_sets_clip_rect_without_touching_the_entrys_own_rect_or_radii() {
        use crate::types::Point;

        // A 32px filler (`h-8`) ahead of the button, inside a 64px box:
        // the button's true bottom (32 + its own 36px height = 68) lands
        // only 4px past the box's bottom edge — a *shallow* clip, well
        // inside the button's own 8px corner radius, so the click points
        // below actually land near the real corner's influence zone
        // rather than far below it.
        let core = CoreMikui::new().child(
            ScrollArea::new().class("h-16").child(
                View::new()
                    .child(View::new().class("h-8"))
                    .child(Button::new("Clipped").on_press(|| {})),
            ),
        );
        let scroll_id = core.tree().get(core.tree().root()).unwrap().children[0];
        let out = walk(&core);

        let scroll_rect = out
            .layouts
            .iter()
            .find(|l| l.node == scroll_id)
            .unwrap()
            .rect;
        // #513 review round 8: the real content/hit clip is the
        // border-inset viewport, not the outer `scroll_rect` — see
        // `render_scroll_area`'s own hit-test narrowing, which now reads
        // from the same `ScrollAreaViewport` every other consumer does.
        let theme = WgpuTheme::default();
        let viewport_rect =
            ScrollAreaViewport::new(scroll_rect, 0.0, theme.tokens.spacing.stroke_width_hairline)
                .rect;
        let hit = out
            .hit_tests
            .first()
            .expect("the button's top sits inside the box; it must still register a hit");

        assert!(
            hit.rect.height_end() > viewport_rect.height_end() + 0.01,
            "precondition: the entry's own rect must stay at its real, \
             unclipped size — not shrunk to the box's bottom edge: {:?} \
             vs viewport {:?}",
            hit.rect,
            viewport_rect
        );
        assert!(
            hit.corner_radii.bottom_left > 0.0 && hit.corner_radii.bottom_right > 0.0,
            "the entry's own corner_radii must stay at their real, painted \
             values — not zeroed or shrunk just because part of the box \
             clipped them away: {:?}",
            hit.corner_radii
        );
        assert_eq!(
            hit.clip_rect,
            Some(viewport_rect),
            "the ScrollArea's own border-inset viewport must be recorded \
             as this entry's separate clip bound"
        );

        let anchor = hit.visible_anchor(Size::new(800.0, 600.0)).unwrap();
        assert_eq!(anchor, hit.rect.intersect(viewport_rect));
        assert!(hit.visible_anchor(Size::new(800.0, 16.0)).is_none());

        // A click just inside the clip boundary, but still within the
        // real corner's own chamfered sliver, must miss — the clip is a
        // hard cut, but the real rounded shape it's cutting into is still
        // genuinely rounded at its own true radius right up to that cut.
        // #513 review round 9: `hit.rect.origin.x` now equals
        // `viewport_rect.origin.x` exactly (the button is laid out flush
        // with the border-inset viewport, not the outer box — this
        // round's own fix), so a point only `0.5` off that shared edge no
        // longer isolates the rounded-corner math: it's well inside the
        // real corner's own 8px-radius arc (~7.65px from the arc's
        // center), so it would hit regardless of rounding — before this
        // round, `hit.rect.origin.x` (`0.0`) sat left of
        // `viewport_rect.origin.x` (the border width), so the same
        // `+0.5` offset landed outside the clip horizontally and missed
        // for that unrelated reason instead. A point `0.1` off *both*
        // the clip's left and bottom edges — right in the corner itself,
        // where the chamfer bites deepest — stays outside the arc
        // (~8.12px from center) and still sits inside both the clip and
        // the button's own bounding box.
        let near_clip_edge_in_real_sliver = Point::new(
            viewport_rect.origin.x + 0.1,
            viewport_rect.height_end() - 0.1,
        );
        assert!(
            crate::pointer::hit_test(&out.hit_tests, near_clip_edge_in_real_sliver).is_none(),
            "a click in the real corner's chamfered sliver must miss, even \
             though it's inside the clip boundary: clicked \
             {near_clip_edge_in_real_sliver:?}"
        );

        // A click past the clip boundary — genuinely scrolled out of
        // view, even though it's still within the control's own real
        // rect — must miss too.
        let past_the_clip_edge = Point::new(
            hit.rect.origin.x + hit.rect.size.width / 2.0,
            viewport_rect.height_end() + 2.0,
        );
        assert!(
            crate::pointer::hit_test(&out.hit_tests, past_the_clip_edge).is_none(),
            "a click past the clip boundary must miss even though it's \
             still within the control's own real rect: clicked \
             {past_the_clip_edge:?}"
        );

        // A click well inside both the clip and the real rounded shape
        // must still hit.
        let visible_center = Point::new(
            hit.rect.origin.x + hit.rect.size.width / 2.0,
            (hit.rect.origin.y + viewport_rect.height_end()) / 2.0,
        );
        assert!(
            crate::pointer::hit_test(&out.hit_tests, visible_center).is_some(),
            "a click well inside the visible, painted region must still \
             hit: clicked {visible_center:?}"
        );
    }

    /// #511 second review round 3, bug 1: `render_scroll_area`'s hit-test
    /// filter used to narrow only `clip_rect` — a plain rectangular bound
    /// — even though the render pass itself opens a genuinely *rounded*
    /// clip (`Scene::push_clip_rounded`). Reproduced via GPU readback: a
    /// button scrolled upward still received a click right at the box's
    /// own rounded top-left corner, fully outside the painted rounded
    /// boundary but still inside `clip_rect`'s plain AABB. `rounded_clip`
    /// now carries this box's own `(viewport.rect, viewport.corner_
    /// radius)`, tested as a real shape in `crate::pointer::hit_entry`.
    #[test]
    fn hit_test_rejects_a_click_at_the_scroll_areas_own_rounded_corner_even_after_scrolling() {
        use crate::types::Point;

        let core = CoreMikui::new().child(
            ScrollArea::new().class("h-16").child(
                View::new()
                    .child(Button::new("Top").on_press(|| {}))
                    .child(View::new().class("h-32")),
            ),
        );
        let scroll_id = core.tree().get(core.tree().root()).unwrap().children[0];
        let out = walk_with_scroll_offsets(&core, &HashMap::from([(scroll_id, 10.0)]));

        let scroll_rect = out
            .layouts
            .iter()
            .find(|l| l.node == scroll_id)
            .unwrap()
            .rect;
        let theme = WgpuTheme::default();
        let viewport = ScrollAreaViewport::new(
            scroll_rect,
            theme.scroll_area_container().corner_radius,
            theme.tokens.spacing.stroke_width_hairline,
        );

        let hit = out
            .hit_tests
            .first()
            .expect("the button must still produce a hit-test entry once scrolled")
            .clone();
        assert_eq!(
            hit.clip_rect,
            Some(viewport.rect),
            "precondition: this box's own border-inset viewport must be \
             the recorded clip"
        );
        assert!(
            hit.rounded_clip.is_some(),
            "precondition: a ScrollArea ancestor must record its own \
             rounded shape — without it there is nothing for this test \
             to exercise"
        );

        // The reviewer's own repro: a point right at the box's own
        // top-left corner. Scrolling up by 10 moved the button's own top
        // edge, and its own corner, 10px above this point — well clear of
        // the button's own (much smaller) corner radius — so the
        // button's real shape admits it, and so does the plain `clip_
        // rect` bound (the pre-fix test). Only the outer box's own
        // rounded mask, now carried on `rounded_clip`, excludes it.
        let corner_point = Point::new(viewport.rect.origin.x + 0.1, viewport.rect.origin.y + 0.1);
        assert!(
            crate::types::rect_contains_rounded(hit.rect, hit.corner_radii, corner_point),
            "precondition: the button's own real shape must admit this \
             point once scrolled — its own corner moved away with the \
             scroll, so nothing about its own rounding should exclude it: \
             button rect {:?}, radii {:?}, point {corner_point:?}",
            hit.rect,
            hit.corner_radii
        );
        assert!(
            crate::types::rect_contains(hit.clip_rect.expect("checked above"), corner_point),
            "precondition: the plain `clip_rect` bound alone must admit \
             this point — that's exactly the pre-fix behavior this test \
             guards against: clip {:?}, point {corner_point:?}",
            viewport.rect
        );
        assert!(
            crate::pointer::hit_test(&out.hit_tests, corner_point).is_none(),
            "a click at the ScrollArea's own rounded top-left corner must \
             miss even after scrolling, even though the button's own \
             shape and the plain `clip_rect` bound both admit it: clicked \
             {corner_point:?}"
        );

        // Still well inside the button, past the viewport's own corner's
        // arc — must still hit.
        let interior_point = Point::new(
            viewport.rect.origin.x + viewport.corner_radius + 2.0,
            viewport.rect.origin.y + viewport.corner_radius + 2.0,
        );
        assert!(
            crate::pointer::hit_test(&out.hit_tests, interior_point).is_some(),
            "a click just past the corner's own arc must still hit: \
             clicked {interior_point:?}"
        );
    }

    /// #511 second review round 3, bug 1 (nested case): every active
    /// `ScrollArea` ancestor's own rounded shape must survive onto a
    /// descendant's `rounded_clip` chain, not just the innermost one —
    /// the same "never drop an ancestor" fix this round's render-side
    /// `ClipMask` already needed for a third nested clip scope.
    #[test]
    fn hit_test_rounded_clip_chain_carries_every_nested_scroll_areas_own_shape() {
        let core = CoreMikui::new().child(
            ScrollArea::new().class("h-48 w-80").child(
                ScrollArea::new().class("h-32 w-64").child(
                    View::new()
                        .child(Button::new("Deep").on_press(|| {}))
                        .child(View::new().class("h-64")),
                ),
            ),
        );
        let outer_id = core.tree().get(core.tree().root()).unwrap().children[0];
        let inner_id = core.tree().get(outer_id).unwrap().children[0];
        let out = walk_with_scroll_offsets(&core, &HashMap::new());

        let outer_rect = out
            .layouts
            .iter()
            .find(|l| l.node == outer_id)
            .unwrap()
            .rect;
        let inner_rect = out
            .layouts
            .iter()
            .find(|l| l.node == inner_id)
            .unwrap()
            .rect;
        let theme = WgpuTheme::default();
        let border_width = theme.tokens.spacing.stroke_width_hairline;
        let radius = theme.scroll_area_container().corner_radius;
        let outer_viewport = ScrollAreaViewport::new(outer_rect, radius, border_width);
        let inner_viewport = ScrollAreaViewport::new(inner_rect, radius, border_width);

        let hit = out
            .hit_tests
            .first()
            .expect("the deeply-nested button must still produce a hit-test entry");
        let chain = hit
            .rounded_clip
            .as_deref()
            .expect("two active ScrollArea ancestors must record their own rounded shapes");
        assert_eq!(
            chain.len(),
            2,
            "both the outer and inner ScrollArea's own shape must survive \
             onto the chain, not just the innermost one: {chain:?}"
        );
        assert!(
            chain.contains(&(
                outer_viewport.rect,
                CornerRadii::all(outer_viewport.corner_radius)
            )),
            "the outer ScrollArea's own shape must be in the chain: {chain:?}"
        );
        assert!(
            chain.contains(&(
                inner_viewport.rect,
                CornerRadii::all(inner_viewport.corner_radius)
            )),
            "the inner ScrollArea's own shape must be in the chain: {chain:?}"
        );
        // Documents the chain's actual order (see `RoundedClipChain`'s own
        // doc comment) without depending on it for correctness — the
        // conjunction test above the two `assert!`s already runs is
        // order-independent: the innermost `ScrollArea`'s own hit-filter
        // runs and appends first, since `walk_children` returns
        // depth-first.
        assert_eq!(
            chain[0],
            (
                inner_viewport.rect,
                CornerRadii::all(inner_viewport.corner_radius)
            ),
            "the inner ScrollArea's own entry lands first in the chain: {chain:?}"
        );
    }

    /// #513 review round 9: a `ScrollArea`'s own border used to shift its
    /// descendants vertically only (`apply_scroll_offsets`'s
    /// `pending_shifts`, round 8) — a full-width child kept the *outer*
    /// box's width and left edge, clipping its own left and right edges
    /// against the border-inset viewport the content clip actually cuts
    /// to. The reviewer's own repro: a `w-80 h-16` `ScrollArea` with a
    /// full-width row, which spanned x=0..320.05 but clipped to x=1..319.
    /// `LeafMeasure::scroll_area_inset` fixes this upstream, in
    /// `layout_container` itself, rather than as a second, horizontal
    /// post-hoc shift here — see that method's own doc comment.
    #[test]
    fn scroll_areas_full_width_child_aligns_with_the_border_inset_viewport_horizontally() {
        let core = CoreMikui::new().child(
            ScrollArea::new()
                .class("w-80 h-16")
                .child(View::new().child(CoreText::new("row"))),
        );
        let scroll_id = core.tree().get(core.tree().root()).unwrap().children[0];
        let row_id = core.tree().get(scroll_id).unwrap().children[0];
        let out = walk(&core);
        let scroll_rect = out
            .layouts
            .iter()
            .find(|l| l.node == scroll_id)
            .expect("scroll layout")
            .rect;
        let row_rect = out
            .layouts
            .iter()
            .find(|l| l.node == row_id)
            .expect("row layout")
            .rect;
        let theme = WgpuTheme::default();
        let viewport =
            ScrollAreaViewport::new(scroll_rect, 0.0, theme.tokens.spacing.stroke_width_hairline)
                .rect;

        assert_eq!(
            row_rect.origin.x, viewport.origin.x,
            "the full-width child's left edge must align with the \
             border-inset viewport's left edge, not the outer box's: \
             row {row_rect:?} vs viewport {viewport:?}"
        );
        assert!(
            (row_rect.width_end() - viewport.width_end()).abs() < 0.01,
            "the full-width child's right edge must align with the \
             border-inset viewport's right edge, not the outer box's: \
             row {row_rect:?} vs viewport {viewport:?}"
        );
    }

    /// #513 review round 9: an auto-height (no explicit `h-*`) `ScrollArea`
    /// used to size its own box to its content's natural height alone,
    /// then the viewport shrank by the border on top of that unchanged
    /// box — so a single row that exactly filled the box's natural height
    /// now overflowed by exactly the border width on each side, clipping
    /// content and showing a scrollbar despite having ample natural room.
    /// `LeafMeasure::scroll_area_inset` folds the border into
    /// `layout_container`'s own padding, so the auto-height box
    /// (`content_height + pad_y * 2.0`) grows to include it from the
    /// start instead.
    #[test]
    fn auto_height_scroll_area_grows_to_fit_its_content_plus_the_border_instead_of_overflowing() {
        let core = CoreMikui::new().child(
            ScrollArea::new()
                .class("w-40")
                .child(CoreText::new("one row")),
        );
        let scroll_id = core.tree().get(core.tree().root()).unwrap().children[0];
        let row_id = core.tree().get(scroll_id).unwrap().children[0];
        let out = walk(&core);
        let scroll_rect = out
            .layouts
            .iter()
            .find(|l| l.node == scroll_id)
            .expect("scroll layout")
            .rect;
        let row_rect = out
            .layouts
            .iter()
            .find(|l| l.node == row_id)
            .expect("row layout")
            .rect;
        let theme = WgpuTheme::default();
        let border_width = theme.tokens.spacing.stroke_width_hairline;

        assert_eq!(
            scroll_rect.size.height,
            row_rect.size.height + border_width * 2.0,
            "an auto-height ScrollArea's own box must grow to fit its \
             content plus the border on both sides, not the content \
             alone — otherwise its viewport ends up narrower than the \
             content it was sized from"
        );
        let viewport = out
            .scroll_viewports
            .get(&scroll_id)
            .copied()
            .expect("viewport");
        let content_len = out
            .scroll_content_lens
            .get(&scroll_id)
            .copied()
            .expect("content_len");
        assert!(
            content_len <= viewport.rect.size.height + 0.01,
            "a single row that fits the box's natural height must not \
             overflow the border-inset viewport and become scrollable: \
             content_len {content_len} vs viewport height {}",
            viewport.rect.size.height
        );
    }

    /// #513 review round 11: an auto-width (no explicit `w-*`) `ScrollArea`
    /// used to size its own box to its content's natural width alone —
    /// `natural_width`'s container arm didn't add `scroll_area_inset`,
    /// unlike `layout_container`'s own box_width (round 9) — so a `w-80`
    /// child stayed 320px wide while its viewport shrank to 318px by the
    /// border, clipping its side edges despite ample room in the 800px-wide
    /// flex row around it. `natural_width`/`min_content_width`'s own
    /// ScrollArea arms now add the same inset `layout_container` does.
    #[test]
    fn auto_width_scroll_area_in_a_flex_row_grows_to_fit_its_child_plus_the_border() {
        let core = CoreMikui::new().child(
            View::new().class("flex").child(
                ScrollArea::new()
                    .class("h-16")
                    .child(View::new().class("w-80 h-8")),
            ),
        );
        let flex_row_id = core.tree().get(core.tree().root()).unwrap().children[0];
        let scroll_id = core.tree().get(flex_row_id).unwrap().children[0];
        let row_id = core.tree().get(scroll_id).unwrap().children[0];
        let out = walk(&core);
        let scroll_rect = out
            .layouts
            .iter()
            .find(|l| l.node == scroll_id)
            .expect("scroll layout")
            .rect;
        let row_rect = out
            .layouts
            .iter()
            .find(|l| l.node == row_id)
            .expect("row layout")
            .rect;
        let theme = WgpuTheme::default();
        let border_width = theme.tokens.spacing.stroke_width_hairline;

        assert_eq!(
            scroll_rect.size.width,
            row_rect.size.width + border_width * 2.0,
            "an auto-width ScrollArea's own box must grow to fit its \
             content plus the border on both sides, not the content \
             alone — otherwise its viewport ends up narrower than the \
             content it was sized from"
        );
    }

    /// The `origin`/`size`-carrying rect of any primitive that has one, or
    /// `None` for `PushClip`/`PopClip` and other geometry-free primitives.
    /// Local to this test module — used to find the subtree's own
    /// scrolled-past content below, not a general-purpose accessor.
    fn primitive_rect(primitive: &Primitive) -> Option<Rect> {
        match primitive {
            Primitive::Quad(q) => Some(q.rect),
            Primitive::Text(t) => Some(t.rect),
            Primitive::Icon(i) => Some(i.rect),
            _ => None,
        }
    }

    /// #336 regression: a `ScrollArea` with a sibling directly below it,
    /// scrolled to a nonzero offset, must not paint its scrolled-past
    /// content over that sibling. Checked at the `Scene::primitives` level
    /// (the same level every other render-output test in this module
    /// works at) rather than with a GPU pixel readback: `render_scroll_area`
    /// must bracket its whole subtree in a `PushClipRounded(own_rect_inset_by_the_
    /// border, ...)` / `PopClip` pair, which is what the renderer's ordered
    /// command path (`render_command::RenderLane::Clip`) turns into an
    /// actual GPU scissor rect at draw time (see `render::mod`'s
    /// `apply_clip_primitive`/`resolved_scissor`). Inset by the border's
    /// own hairline width (#513 review follow-up), not the bare box — see
    /// this function's own `push_clip` call site for why a bare
    /// `own_rect` would let scrolled content paint over the #505 border
    /// itself.
    #[test]
    fn render_scroll_area_brackets_its_subtree_in_a_clip_scope_bounded_to_its_own_box() {
        let core = CoreMikui::new()
            .child(
                ScrollArea::new().class("h-16").child(
                    View::new()
                        .child(CoreText::new("line one"))
                        .child(CoreText::new("line two"))
                        .child(CoreText::new("line three"))
                        .child(CoreText::new("line four"))
                        .child(CoreText::new("line five")),
                ),
            )
            .child(CoreText::new("sibling below"));
        let scroll_id = core.tree().get(core.tree().root()).unwrap().children[0];

        // A modest, non-maximal offset — at the clamped *max* offset the
        // content's bottom lines up exactly with the box's own bottom, so
        // nothing would overflow past it even with no clip at all, making
        // the test pass vacuously. This offset is well short of that.
        let scroll_offsets = HashMap::from([(scroll_id, 5.0)]);
        let out = walk_with_scroll_offsets(&core, &scroll_offsets);

        let scroll_rect = out
            .layouts
            .iter()
            .find(|l| l.node == scroll_id)
            .expect("ScrollArea must have its own layout entry")
            .rect;

        let hairline = WgpuTheme::default().tokens.spacing.stroke_width_hairline;
        let expected_clip_rect = scroll_rect.inset(Insets::all(hairline));
        let push_idx = out
            .scene
            .primitives
            .iter()
            .position(|p| matches!(p, Primitive::PushClipRounded(r, _) if *r == expected_clip_rect))
            .expect(
                "render_scroll_area must open a rounded clip scope (#511) bounded to its own \
                 box, inset by the border's own hairline width",
            );
        let pop_idx = out.scene.primitives[push_idx..]
            .iter()
            .position(|p| matches!(p, Primitive::PopClip))
            .map(|offset| push_idx + offset)
            .expect("every PushClip must have a matching PopClip");

        // Precondition: the bracketed subtree really does contain a
        // primitive extending past the ScrollArea's own bottom edge — the
        // #328 overflow-not-overlap layout contract the test above this
        // one already covers, restated here so this test cannot pass
        // vacuously if that contract ever regresses and nothing inside the
        // bracket overflows at all.
        let bracket_has_overflowing_primitive = out.scene.primitives[push_idx + 1..pop_idx]
            .iter()
            .filter_map(primitive_rect)
            .any(|r| r.height_end() > scroll_rect.height_end() + 0.01);
        assert!(
            bracket_has_overflowing_primitive,
            "the bracketed subtree must contain at least one primitive \
             extending past the ScrollArea's own box, or this test cannot \
             distinguish a clipped render from an unclipped one"
        );

        // The sibling paints after the bracket closes, outside it.
        let sibling_idx = out.scene.primitives[pop_idx..]
            .iter()
            .position(|p| matches!(p, Primitive::Text(t) if t.content == "sibling below"));
        assert!(
            sibling_idx.is_some(),
            "the sibling below the ScrollArea must paint after its clip scope closes"
        );
    }

    /// #328's cache-poisoning requirement: `WalkCache` keys on
    /// `(subtree_revision, rect, foreground)`, and a `ScrollArea`'s own
    /// rect never changes when its content scrolls — without explicitly
    /// poisoning its cache entry (see `render_scroll_area`'s
    /// `stats.saw_custom = true`), a second walk at a different offset
    /// would hit the cache and replay the first offset's stale frame.
    #[test]
    fn walk_app_tree_cached_moves_scrolled_content_on_a_second_walk_at_a_different_offset() {
        let core = CoreMikui::new().child(
            ScrollArea::new().class("h-16").child(
                View::new()
                    .child(CoreText::new("line one"))
                    .child(CoreText::new("line two"))
                    .child(CoreText::new("line three"))
                    .child(CoreText::new("line four"))
                    .child(CoreText::new("line five")),
            ),
        );
        let scroll_id = core.tree().get(core.tree().root()).unwrap().children[0];
        let registry = WgpuRendererRegistry::with_defaults();
        let text_system = BitmapTextSystem::new();
        let mut cache = WalkCache::new();

        let options_0 = WalkOptions {
            viewport: Size::new(800.0, 600.0),
            theme: WgpuTheme::default(),
            text_system: &text_system,
            slug_font_id: None,
            slug_font_id_bold: None,
            slug_font_id_medium: None,
            caret_visible: true,
            focus_ring_fade_delta: 1.0,
            scroll_offsets: &HashMap::from([(scroll_id, 0.0)]),
            hovered_node: None,
            armed_node: None,
            focused_node: None,
            root_backdrop: None,
            blend_space: BlendSpace::Linear,
        };
        let (out_0, _) =
            walk_app_tree_cached(core.tree(), &registry, &options_0, &mut cache).expect("walk 0");

        // Well within the clamp range — see the sibling test's own note.
        let offsets_5 = HashMap::from([(scroll_id, 5.0)]);
        let options_5 = WalkOptions {
            viewport: Size::new(800.0, 600.0),
            theme: WgpuTheme::default(),
            text_system: &text_system,
            slug_font_id: None,
            slug_font_id_bold: None,
            slug_font_id_medium: None,
            caret_visible: true,
            focus_ring_fade_delta: 1.0,
            scroll_offsets: &offsets_5,
            hovered_node: None,
            armed_node: None,
            focused_node: None,
            root_backdrop: None,
            blend_space: BlendSpace::Linear,
        };
        let (out_5, _) =
            walk_app_tree_cached(core.tree(), &registry, &options_5, &mut cache).expect("walk 5");

        let y_at = |out: &WalkOutput, node: NodeId| {
            out.layouts
                .iter()
                .find(|l| l.node == node)
                .unwrap()
                .rect
                .origin
                .y
        };
        let text_ids: Vec<NodeId> = out_0
            .layouts
            .iter()
            .filter(|l| l.node != scroll_id)
            .map(|l| l.node)
            .collect();
        for id in text_ids {
            assert!(
                (y_at(&out_5, id) - (y_at(&out_0, id) - 5.0)).abs() < 0.01,
                "a second cached walk at a different offset must not replay \
                 the first offset's stale position for node {id:?}"
            );
        }
    }

    fn toggle_track_x(primitive: &Primitive, color: Color) -> Option<f32> {
        match primitive {
            Primitive::Quad(q) if q.fill == color => Some(q.rect.origin.x),
            #[cfg(feature = "slug")]
            Primitive::VectorPathWithBorder { fill, .. } if fill.fill_color == Some(color) => {
                Some(fill.origin_px[0])
            }
            _ => None,
        }
    }

    /// #580's own cache-poisoning requirement, exercised end to end
    /// through the *cached* walk entry point `WgpuApp` actually calls
    /// (not just `bridge.rs`'s isolated-ctx tests, nor `pointer.rs`'s
    /// direct `dispatch_custom_click` tests — neither exercises walk →
    /// activate → walk). `NodeKind::Custom`'s `stats.saw_custom`
    /// bookkeeping (this module's own doc) already forces every subtree
    /// containing one to never be cache-served at all; this test proves
    /// that guarantee actually holds for `"toggle"` rather than just
    /// trusting the doc comment.
    #[test]
    fn walk_app_tree_cached_repaints_a_toggle_after_activate_not_a_stale_frame() {
        use mikui_core::components::{toggle::activate, Toggle};

        let mut core = CoreMikui::new().child(Toggle::new().checked(false));
        let toggle_id = core.tree().get(core.tree().root()).unwrap().children[0];
        let registry = WgpuRendererRegistry::with_defaults();
        let text_system = BitmapTextSystem::new();
        let style = WgpuTheme::default().toggle();
        let mut cache = WalkCache::new();
        let scroll_offsets = HashMap::new();
        let options = WalkOptions {
            viewport: Size::new(800.0, 600.0),
            theme: WgpuTheme::default(),
            text_system: &text_system,
            slug_font_id: None,
            slug_font_id_bold: None,
            slug_font_id_medium: None,
            caret_visible: true,
            focus_ring_fade_delta: 1.0,
            scroll_offsets: &scroll_offsets,
            hovered_node: None,
            armed_node: None,
            focused_node: None,
            root_backdrop: None,
            blend_space: BlendSpace::Linear,
        };

        let has_on_fill = |out: &WalkOutput| {
            out.scene
                .primitives
                .iter()
                .any(|p| toggle_track_x(p, style.on_fill).is_some())
        };

        let (out_off, _) =
            walk_app_tree_cached(core.tree(), &registry, &options, &mut cache).expect("walk off");
        assert!(!has_on_fill(&out_off), "must start painted off");

        activate(core.tree_mut(), toggle_id);

        let (out_on, _) =
            walk_app_tree_cached(core.tree(), &registry, &options, &mut cache).expect("walk on");
        assert!(
            has_on_fill(&out_on),
            "a second cached walk after activate must repaint the toggle's \
             ON fill, not replay a stale OFF frame"
        );
    }

    /// Same cache-poisoning guarantee as the toggle test above, for
    /// `"segmented_select"`.
    #[test]
    fn walk_app_tree_cached_repaints_a_segmented_select_after_select_not_a_stale_frame() {
        use mikui_core::components::{segmented_select::select, SegmentedSelect};

        let mut core =
            CoreMikui::new().child(SegmentedSelect::new().option("A").option("B").option("C"));
        let select_id = core.tree().get(core.tree().root()).unwrap().children[0];
        let registry = WgpuRendererRegistry::with_defaults();
        let text_system = BitmapTextSystem::new();
        let style = WgpuTheme::default().segmented_select();
        let mut cache = WalkCache::new();
        let scroll_offsets = HashMap::new();
        let options = WalkOptions {
            viewport: Size::new(800.0, 600.0),
            theme: WgpuTheme::default(),
            text_system: &text_system,
            slug_font_id: None,
            slug_font_id_bold: None,
            slug_font_id_medium: None,
            caret_visible: true,
            focus_ring_fade_delta: 1.0,
            scroll_offsets: &scroll_offsets,
            hovered_node: None,
            armed_node: None,
            focused_node: None,
            root_backdrop: None,
            blend_space: BlendSpace::Linear,
        };

        let highlight_x = |out: &WalkOutput| {
            out.scene
                .primitives
                .iter()
                .filter_map(|p| match p {
                    Primitive::Quad(q) if q.fill == style.highlight_fill => Some(q.rect.origin.x),
                    #[cfg(feature = "slug")]
                    Primitive::VectorPath(path)
                        if path.fill_color == Some(style.highlight_fill) =>
                    {
                        Some(path.origin_px[0])
                    }
                    _ => None,
                })
                .next()
                .expect("highlight chrome present")
        };

        let (out_0, _) =
            walk_app_tree_cached(core.tree(), &registry, &options, &mut cache).expect("walk 0");
        let x_0 = highlight_x(&out_0);

        select(core.tree_mut(), select_id, 2);

        let (out_2, _) =
            walk_app_tree_cached(core.tree(), &registry, &options, &mut cache).expect("walk 2");
        assert!(
            highlight_x(&out_2) > x_0,
            "a second cached walk after select(2) must repaint the highlight \
             at the new segment, not replay a stale frame"
        );
    }

    /// Same cache-poisoning guarantee as the toggle/segmented_select
    /// tests above, for `"slider"`.
    #[test]
    fn walk_app_tree_cached_repaints_a_slider_after_set_value_not_a_stale_frame() {
        use mikui_core::components::{slider::set_value, Slider};

        let mut core =
            CoreMikui::new().child(Slider::new().min(0.0).max(10.0).step(1.0).value(0.0));
        let slider_id = core.tree().get(core.tree().root()).unwrap().children[0];
        let registry = WgpuRendererRegistry::with_defaults();
        let text_system = BitmapTextSystem::new();
        let mut cache = WalkCache::new();
        let scroll_offsets = HashMap::new();
        let options = WalkOptions {
            viewport: Size::new(800.0, 600.0),
            theme: WgpuTheme::default(),
            text_system: &text_system,
            slug_font_id: None,
            slug_font_id_bold: None,
            slug_font_id_medium: None,
            caret_visible: true,
            focus_ring_fade_delta: 1.0,
            scroll_offsets: &scroll_offsets,
            hovered_node: None,
            armed_node: None,
            focused_node: None,
            root_backdrop: None,
            blend_space: BlendSpace::Linear,
        };

        let style = options.theme.retained_slider();
        let (out_0, _) =
            walk_app_tree_cached(core.tree(), &registry, &options, &mut cache).expect("walk 0");
        let x_0 = painted_slider_thumb(&out_0.scene, style).origin.x;

        set_value(core.tree_mut(), slider_id, 10.0);

        let (out_10, _) =
            walk_app_tree_cached(core.tree(), &registry, &options, &mut cache).expect("walk 10");
        assert!(
            painted_slider_thumb(&out_10.scene, style).origin.x > x_0,
            "a second cached walk after set_value(10.0) must repaint the \
             thumb at the new position, not replay a stale frame"
        );
    }

    /// #533 review round 3: `CacheKey` must key on
    /// disabled-layer support, the same way it already
    /// keys on `blend_space` (#506 review round 10) — a cache entry built
    /// with the capability on bakes a disabled button's *enabled*-look
    /// colors wrapped in `PushLayer`/`PopLayer` markers; reusing that entry
    /// for a caller whose capability is now off replays markers the
    /// embedded/web renderer silently ignores, painting the button at full
    /// strength instead of the CPU-dimmed primitives a fresh walk would
    /// produce. Walks an unchanged tree first with the capability on, then
    /// again (same cache, same `rect`/`blend_space`/colors — only the
    /// capability flips) with it off, and asserts the second walk's scene
    /// matches a *fresh*, uncached walk under the same `false` options —
    /// not a stale `PushLayer`-wrapped replay.
    #[test]
    fn walk_app_tree_cached_repaints_without_layer_markers_after_the_capability_drops() {
        let disabled = CoreMikui::new().child(
            Button::new("Save")
                .variant(ButtonVariant::Primary)
                .on_press(|| {})
                .disabled(true),
        );
        let registry = WgpuRendererRegistry::with_defaults();
        let text_system = BitmapTextSystem::new();
        let mut cache = WalkCache::new();
        let scroll_offsets = HashMap::new();
        let base_options = WalkOptions {
            viewport: Size::new(800.0, 600.0),
            theme: WgpuTheme::default(),
            text_system: &text_system,
            slug_font_id: None,
            slug_font_id_bold: None,
            slug_font_id_medium: None,
            caret_visible: true,
            focus_ring_fade_delta: 1.0,
            scroll_offsets: &scroll_offsets,
            hovered_node: None,
            armed_node: None,
            focused_node: None,
            root_backdrop: None,
            blend_space: BlendSpace::Linear,
        };

        let (out_layered, _) = walk_app_tree_cached_with_capabilities(
            disabled.tree(),
            &registry,
            &base_options,
            &mut cache,
            true,
        )
        .expect("walk with capability on");
        assert!(
            out_layered
                .scene
                .primitives
                .iter()
                .any(|p| matches!(p, Primitive::PushLayer(_))),
            "sanity: the first walk must actually cache a layered entry"
        );

        let (out_cached, _) =
            walk_app_tree_cached(disabled.tree(), &registry, &base_options, &mut cache)
                .expect("walk with capability off, same cache");

        assert!(
            !out_cached
                .scene
                .primitives
                .iter()
                .any(|p| matches!(p, Primitive::PushLayer(_) | Primitive::PopLayer)),
            "a cache entry built with the capability on must not be replayed \
             once it's off — got {:?}",
            out_cached.scene.primitives
        );

        let out_fresh = walk_app_tree(disabled.tree(), &registry, &base_options)
            .expect("fresh uncached walk with capability off");
        let quad_fill = |out: &WalkOutput| {
            out.scene
                .primitives
                .iter()
                .find_map(|p| match p {
                    Primitive::Quad(q) => Some(q.fill),
                    _ => None,
                })
                .expect("disabled button must paint a quad")
        };
        assert_eq!(
            quad_fill(&out_cached),
            quad_fill(&out_fresh),
            "the second (capability-off) cached walk must match a fresh \
             uncached walk under the same options, not a stale layered one"
        );
    }

    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn text_field_preedit_caret_and_reduced_motion_after_preedit() {
        // The preference is process-wide; isolate it from parallel blink tests.
        const CHILD: &str = "MIKUI_TEST_PREEDIT_REDUCED_MOTION";
        if std::env::var_os(CHILD).is_none() {
            let status = std::process::Command::new(std::env::current_exe().unwrap())
                .args([
                    "--exact",
                    "walker::tests::text_field_preedit_caret_and_reduced_motion_after_preedit",
                    "--nocapture",
                ])
                .env(CHILD, "1")
                .status()
                .unwrap();
            assert!(status.success());
            return;
        }

        let mut core = CoreMikui::new().child(mikui_core::components::TextField::new("hi"));
        let field = core.tree().get(core.tree().root()).unwrap().children[0];
        core.tree_mut().focus_text_field(field);
        let mut preedit = crate::text_edit::TextEditState::from_parts("hi", 2, None);
        preedit.set_composing("に", Some(3));
        let registry = WgpuRendererRegistry::with_defaults();
        let text_system = BitmapTextSystem::new();
        let mut cache = WalkCache::new();
        let mut paint = |composition: Option<bool>, caret_visible| {
            let options = WalkOptions {
                viewport: Size::new(320.0, 200.0),
                theme: WgpuTheme::default(),
                text_system: &text_system,
                slug_font_id: None,
                slug_font_id_bold: None,
                slug_font_id_medium: None,
                caret_visible,
                focus_ring_fade_delta: 1.0,
                scroll_offsets: &HashMap::new(),
                hovered_node: None,
                armed_node: None,
                focused_node: None,
                root_backdrop: None,
                blend_space: BlendSpace::Linear,
            };
            walk_app_tree_cached_with_preedit(
                core.tree(),
                &registry,
                &options,
                &mut cache,
                false,
                composition.map(|show_caret| PreeditPaint {
                    node: field,
                    state: &preedit,
                    show_caret,
                }),
            )
            .unwrap()
            .0
            .scene
            .primitives
        };
        let quads = |primitives: &[Primitive]| {
            primitives
                .iter()
                .filter(|p| matches!(p, Primitive::Quad(_)))
                .count()
        };
        let _lock = crate::transitions::tests::preference();
        for reduced_motion in [false, true] {
            mikui_runtime::set_reduced_motion(reduced_motion);
            let hidden = paint(Some(false), false);
            let visible = paint(Some(true), false);
            assert_eq!(quads(&visible), quads(&hidden) + 1);
            assert_eq!(paint(Some(false), true), hidden);
            assert_eq!(paint(Some(true), true), visible);

            // End preedit while still focused, reusing the same walk cache.
            let committed_off = paint(None, false);
            let committed_on = paint(None, true);
            assert_eq!(
                quads(&committed_off),
                quads(&committed_on) - usize::from(!reduced_motion),
            );
        }
    }

    #[test]
    fn text_field_preedit_hides_placeholder_and_blur_restores_disabled_layer_placeholder() {
        let mut core =
            CoreMikui::new().child(mikui_core::components::TextField::new("").placeholder("Email"));
        let field = core.tree().get(core.tree().root()).unwrap().children[0];
        core.tree_mut().focus_text_field(field);
        let mut preedit = crate::text_edit::TextEditState::new("");
        preedit.set_composing("日本", Some(6));
        let text_system = BitmapTextSystem::new();
        let registry = WgpuRendererRegistry::with_defaults();
        let options = WalkOptions {
            viewport: Size::new(320.0, 200.0),
            theme: WgpuTheme::default(),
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
            root_backdrop: Some(Color::rgba(0.0, 0.0, 0.0, 0.0)),
            blend_space: BlendSpace::Linear,
        };
        let mut cache = WalkCache::new();
        let mut paint = |tree: &AppTree| {
            walk_app_tree_cached_with_preedit(
                tree,
                &registry,
                &options,
                &mut cache,
                true,
                Some(PreeditPaint {
                    node: field,
                    state: &preedit,
                    show_caret: true,
                }),
            )
            .unwrap()
            .0
        };

        let composing = paint(core.tree());
        let texts = text_primitives(&composing.scene);
        assert!(texts.iter().any(|text| text.content == "日本"));
        assert!(!texts.iter().any(|text| text.content == "Email"));

        // A stale paint preview must not survive focus loss or disabling.
        core.tree_mut().blur_text_field();
        let blurred = paint(core.tree());
        assert!(text_primitives(&blurred.scene)
            .iter()
            .any(|text| text.content == "Email"));
        assert!(!text_primitives(&blurred.scene)
            .iter()
            .any(|text| text.content == "日本"));

        let NodeKind::TextField(props) = &mut core.tree_mut().get_mut(field).unwrap().kind else {
            unreachable!()
        };
        props.disabled = true;
        core.tree_mut().mark_dirty();
        let disabled = paint(core.tree());
        let primitives = &disabled.scene.primitives;
        let start = primitives
            .iter()
            .position(|p| matches!(p, Primitive::PushLayer(_)))
            .expect("disabled field uses an opacity layer over a transparent backdrop");
        let end = primitives
            .iter()
            .position(|p| matches!(p, Primitive::PopLayer))
            .expect("disabled layer is balanced");
        assert!(start < end);
        assert!(primitives[start..end].iter().any(|p| {
            matches!(p, Primitive::Text(text)
                if text.content == "Email"
                    && text.style.color == options.theme.tokens.muted_foreground)
        }));
        assert!(!text_primitives(&disabled.scene)
            .iter()
            .any(|text| text.content == "日本"));
    }

    /// #312: `NodeKind::TextField` paints the same input chrome + value
    /// text `components::text_field_editable` (#185) already painted, and
    /// registers a (never-firing) hit entry so `app.rs` can click-to-focus
    /// it — the same `ClickHit` shape a disabled/action-less `Button`
    /// already produces.
    #[test]
    fn text_field_paints_box_value_text_and_a_non_firing_hit_entry() {
        let core = CoreMikui::new().child(mikui_core::components::TextField::new("hello"));
        let out = walk(&core);

        let quads = out
            .scene
            .primitives
            .iter()
            .filter(|p| crate::components::input_toast_chrome_tests::input_fill(p).is_some())
            .count();
        assert!(quads >= 1, "text field must paint an input box");
        let texts = text_primitives(&out.scene);
        assert_eq!(texts.len(), 1);
        assert_eq!(texts[0].content, "hello");

        assert_eq!(out.hit_tests.len(), 1);
        assert_eq!(out.hit_tests[0].action, None);
        assert!(!out.hit_tests[0].disabled);
    }

    /// An empty field shows its placeholder; a non-empty one doesn't.
    #[test]
    fn text_field_shows_placeholder_only_when_the_value_is_empty() {
        let core =
            CoreMikui::new().child(mikui_core::components::TextField::new("").placeholder("Email"));
        let out = walk(&core);
        let texts = text_primitives(&out.scene);
        assert!(
            texts.iter().any(|t| t.content == "Email"),
            "an empty field must paint its placeholder"
        );

        let core = CoreMikui::new()
            .child(mikui_core::components::TextField::new("a").placeholder("Email"));
        let out = walk(&core);
        let texts = text_primitives(&out.scene);
        assert_eq!(texts.len(), 1);
        assert_eq!(texts[0].content, "a");
    }

    /// #433: a `TextField`'s laid-out height must be the theme's own
    /// `spacing.input_height` (shadcn `Input`'s fixed `h-9`, 36px) — not
    /// the pre-#433 line-height + padding derivation, which with the
    /// recipe's small vertical padding landed well short of that box.
    #[test]
    fn text_field_height_matches_the_theme_input_height_token() {
        let core = CoreMikui::new().child(mikui_core::components::TextField::new("hi"));
        let out = walk(&core);
        let field = texts_first_node(&core);
        let rect = out
            .layouts
            .iter()
            .find(|l| l.node == field)
            .expect("text field has a layout entry")
            .rect;
        assert_eq!(
            rect.size.height,
            WgpuTheme::default().tokens.spacing.input_height
        );
    }

    /// #437: `WgpuLeafMeasure::measure_text_field`'s content-driven
    /// (`max_width_px: None`) branch must measure `value`/`placeholder`
    /// against the real resolved input font size for the measurer's own
    /// `viewport_width` — not the pre-#437 bug of always measuring against
    /// `TextVariant::Body`'s flat 16px (`text_font_size_px`'s lookup,
    /// unrelated to `WgpuTheme::input`'s 14px `md:text-sm`), which stayed
    /// wrong even at desktop widths. A wider resolved font (narrow
    /// viewport's 16px `text-base`) must measure a wider box than the
    /// narrower one (desktop's 14px `md:text-sm`) for the same content.
    #[test]
    fn measure_text_field_content_driven_width_tracks_the_viewport_resolved_font_size() {
        let theme = WgpuTheme::default();
        let text_system = BitmapTextSystem::new();
        let narrow_measure = WgpuLeafMeasure {
            theme: &theme,
            text_system: &text_system,
            slug_font_id: None,
            slug_font_id_bold: None,
            slug_font_id_medium: None,
            viewport_width: 320.0,
        };
        let desktop_measure = WgpuLeafMeasure {
            theme: &theme,
            text_system: &text_system,
            slug_font_id: None,
            slug_font_id_bold: None,
            slug_font_id_medium: None,
            viewport_width: 1024.0,
        };
        let style = ResolvedStyle::default();
        let narrow_width = narrow_measure
            .measure_text_field("hello world", "", &style, None)
            .size
            .width;
        let desktop_width = desktop_measure
            .measure_text_field("hello world", "", &style, None)
            .size
            .width;

        assert!(
            narrow_width > desktop_width,
            "narrow viewport's larger (16px) font must measure a wider box \
             than desktop's smaller (14px) one for identical content \
             (narrow={narrow_width}, desktop={desktop_width})"
        );

        // Pre-#437, both would have measured identically — a flat
        // `TextVariant::Body` 16px regardless of `viewport_width` — so
        // this specifically pins the *desktop* leg to the real `md:text-sm`
        // font, not the bug's accidental-16px-everywhere value.
        let expected_desktop_text_width = desktop_measure
            .measure_sized_text(
                "hello world",
                14.0,
                20.0,
                TextAlign::Start,
                None,
                crate::types::FontWeight::Regular,
            )
            .size
            .width;
        let input_style = theme.input_for_viewport(false, 1024.0);
        assert_eq!(
            desktop_width,
            expected_desktop_text_width + input_style.padding.left + input_style.padding.right
        );
    }

    /// #437: `render_text_field` must paint its value text at
    /// [`WgpuTheme::input_for_viewport`]'s real resolution for the walk's
    /// own `WalkOptions::viewport` — shadcn's `text-base` (16px/24px)
    /// below the `md:` breakpoint, `md:text-sm` (14px/20px) at/above it —
    /// not always the pre-#437 desktop-only branch.
    #[test]
    fn text_field_value_text_resolves_the_viewport_aware_font_size() {
        let core = CoreMikui::new().child(mikui_core::components::TextField::new("hi"));

        let narrow = walk_with_viewport(&core, Size::new(320.0, 600.0));
        let narrow_text = &text_primitives(&narrow.scene)[0];
        assert_eq!(narrow_text.style.font_size_px, 16.0);
        assert_eq!(narrow_text.style.line_height_px, 24.0);

        let desktop = walk_with_viewport(&core, Size::new(1024.0, 600.0));
        let desktop_text = &text_primitives(&desktop.scene)[0];
        assert_eq!(desktop_text.style.font_size_px, 14.0);
        assert_eq!(desktop_text.style.line_height_px, 20.0);
    }

    /// #437: the placeholder text (a separate `ctx.scene.text` call from
    /// the value text — see `render_text_field`) must resolve the same
    /// viewport-aware font size, since both are the same `InputStyle::
    /// text_style`.
    #[test]
    fn text_field_placeholder_text_resolves_the_viewport_aware_font_size() {
        let core =
            CoreMikui::new().child(mikui_core::components::TextField::new("").placeholder("hi"));

        let narrow = walk_with_viewport(&core, Size::new(320.0, 600.0));
        let narrow_text = &text_primitives(&narrow.scene)[0];
        assert_eq!(narrow_text.style.font_size_px, 16.0);

        let desktop = walk_with_viewport(&core, Size::new(1024.0, 600.0));
        let desktop_text = &text_primitives(&desktop.scene)[0];
        assert_eq!(desktop_text.style.font_size_px, 14.0);
    }

    /// #437: an invalid field's value text must resolve the same
    /// viewport-aware font size as a valid one — [`WgpuTheme::
    /// input_invalid_for_viewport`] tracks [`WgpuTheme::input_for_viewport`]'s
    /// own breakpoint, it doesn't pin the desktop branch.
    #[test]
    fn invalid_text_field_value_text_resolves_the_viewport_aware_font_size() {
        let core =
            CoreMikui::new().child(mikui_core::components::TextField::new("hi").invalid(true));

        let narrow = walk_with_viewport(&core, Size::new(320.0, 600.0));
        let narrow_text = &text_primitives(&narrow.scene)[0];
        assert_eq!(narrow_text.style.font_size_px, 16.0);
    }

    /// Disabled chrome dims fill/stroke and registers a non-firing,
    /// disabled blocker, mirroring `disabled_button_paints_dimmed_chrome_and_registers_a_blocker`.
    #[test]
    fn disabled_text_field_paints_dimmed_chrome_and_registers_a_disabled_blocker() {
        // #549: the idle fill this test dims is the translucent
        // `dark:bg-input/30` tint, which is dark-mode-only — the light
        // default's idle fill is always fully transparent regardless of
        // disabled state, so this exercises `WgpuTheme::dark()` explicitly.
        let idle = CoreMikui::new().child(mikui_core::components::TextField::new("hi"));
        let idle_out = walk_with_theme(&idle, WgpuTheme::dark());
        let idle_quad = idle_out
            .scene
            .primitives
            .iter()
            .find_map(|p| match p {
                Primitive::Quad(q) => Some(*q),
                _ => None,
            })
            .expect("idle field must paint a quad");

        let disabled =
            CoreMikui::new().child(mikui_core::components::TextField::new("hi").disabled(true));
        let disabled_out = walk_with_theme(&disabled, WgpuTheme::dark());
        let disabled_quad = disabled_out
            .scene
            .primitives
            .iter()
            .find_map(|p| match p {
                Primitive::Quad(q) => Some(*q),
                _ => None,
            })
            .expect("disabled field must still paint a quad");

        assert_ne!(
            idle_quad.fill, disabled_quad.fill,
            "disabled must dim the fill"
        );
        assert_eq!(disabled_out.hit_tests.len(), 1);
        let blocker = disabled_out.hit_tests[0].clone();
        assert!(blocker.disabled);
        assert_eq!(blocker.action, None);
    }

    /// Invalid gets the destructive-stroke treatment regardless of focus
    /// (#312's `aria-invalid` convention).
    #[test]
    fn invalid_text_field_uses_the_destructive_stroke_color() {
        let valid = CoreMikui::new().child(mikui_core::components::TextField::new("hi"));
        let valid_out = walk(&valid);
        let valid_stroke = valid_out
            .scene
            .primitives
            .iter()
            .find_map(crate::components::input_toast_chrome_tests::input_stroke_color)
            .expect("valid field must paint a stroked box");

        let invalid =
            CoreMikui::new().child(mikui_core::components::TextField::new("hi").invalid(true));
        let invalid_out = walk(&invalid);
        let invalid_stroke = invalid_out
            .scene
            .primitives
            .iter()
            .find_map(crate::components::input_toast_chrome_tests::input_stroke_color)
            .expect("invalid field must paint a stroked quad");

        assert_ne!(valid_stroke, invalid_stroke);
        assert_eq!(invalid_stroke, WgpuTheme::default().tokens.destructive);
    }

    /// The reference excludes border-color from its transition properties.
    /// Focused border paint must therefore be independent of halo progress.
    #[test]
    fn focused_input_border_switches_before_the_halo_fades_in() {
        let mut core = CoreMikui::new().child(mikui_core::components::TextField::new("hi"));
        let field = texts_first_node(&core);
        core.tree_mut().focus_text_field(field);

        let stroke_at = |theme: WgpuTheme, delta: f32| {
            let registry = WgpuRendererRegistry::with_defaults();
            let text_system = BitmapTextSystem::new();
            let options = WalkOptions {
                viewport: Size::new(800.0, 600.0),
                theme,
                text_system: &text_system,
                slug_font_id: None,
                slug_font_id_bold: None,
                slug_font_id_medium: None,
                caret_visible: true,
                focus_ring_fade_delta: delta,
                scroll_offsets: &HashMap::new(),
                hovered_node: None,
                armed_node: None,
                focused_node: None,
                root_backdrop: None,
                blend_space: BlendSpace::Linear,
            };
            let out = walk_app_tree(core.tree(), &registry, &options).expect("walk");
            out.scene
                .primitives
                .iter()
                .find_map(crate::components::input_toast_chrome_tests::input_stroke_color)
                .expect("focused field must paint a stroked box")
        };

        for theme in [WgpuTheme::light(), WgpuTheme::dark()] {
            let focused_stroke = theme.input(true).stroke;
            assert_ne!(theme.input(false).stroke, focused_stroke);
            for delta in [0.0, 1.0 / 3.0, 2.0 / 3.0, 1.0] {
                assert_eq!(stroke_at(theme, delta), focused_stroke);
            }
        }
    }

    /// The caret only paints while the node is the tree's
    /// `focused_text_field` — matching a real `<input>` that draws no
    /// caret once it loses focus. `walk`'s default `focus_ring_fade_delta`
    /// (1.0, fully faded in) also means focusing adds the #480 halo ring
    /// alongside the caret bar — two extra quads, not one.
    #[test]
    fn caret_paints_only_while_the_field_is_focused() {
        let mut core = CoreMikui::new().child(mikui_core::components::TextField::new("hi"));
        let field = texts_first_node(&core);

        let unfocused_out = walk(&core);
        let unfocused_quads = unfocused_out
            .scene
            .primitives
            .iter()
            .filter(|p| crate::components::input_toast_chrome_tests::input_fill(p).is_some())
            .count();

        core.tree_mut().focus_text_field(field);
        let focused_out = walk(&core);
        let focused_quads = focused_out
            .scene
            .primitives
            .iter()
            .filter(|p| crate::components::input_toast_chrome_tests::input_fill(p).is_some())
            .count();

        assert_eq!(
            focused_quads,
            unfocused_quads + 2,
            "focus must add exactly two quads over the unfocused box: the \
             caret bar and the #480 halo ring"
        );
    }

    /// #359: a `focus:` override must not apply while the field is
    /// unfocused — the same exact-condition guard `hover:`/`active:` use
    /// for `hovered_node`/`armed_node`.
    #[test]
    fn focus_state_variant_does_not_apply_while_unfocused() {
        let core = CoreMikui::new().child(
            mikui_core::components::TextField::new("hi")
                .class("focus:bg-card focus:text-foreground"),
        );
        let out = walk(&core);
        let fill = out
            .scene
            .primitives
            .iter()
            .find_map(crate::components::input_toast_chrome_tests::input_fill)
            .expect("field must paint a quad");
        let theme = WgpuTheme::default();
        let expected = theme.input(false).fill;
        // A Slug border-only path omits the invisible fill's RGB payload.
        let expected = if expected.a == 0.0 {
            Color::TRANSPARENT
        } else {
            expected
        };
        let fill = if fill.a == 0.0 {
            Color::TRANSPARENT
        } else {
            fill
        };
        assert_eq!(
            fill, expected,
            "an unfocused field must keep the plain idle look, ignoring the focus: override"
        );
    }

    /// #359: a class-declared `focus:` override wins over the theme's own
    /// built-in focus look while the field is actually focused, mirroring
    /// `hover:`'s override precedence on `Button` (#294).
    #[test]
    fn focus_state_variant_overrides_fill_while_focused() {
        let mut core = CoreMikui::new().child(
            mikui_core::components::TextField::new("hi")
                .class("focus:bg-card focus:text-foreground"),
        );
        let field = texts_first_node(&core);
        core.tree_mut().focus_text_field(field);

        let out = walk(&core);
        let fill = out
            .scene
            .primitives
            .iter()
            .find_map(crate::components::input_toast_chrome_tests::input_fill)
            .expect("focused field must paint a quad");
        let theme = WgpuTheme::default();
        assert_eq!(
            fill,
            color_role_fill(ColorRole::Card, &theme),
            "the focus: override's bg-card must apply while the field is focused"
        );
        assert_ne!(
            fill,
            theme.input(true).fill,
            "the built-in focus fill must not win once a focus: override is declared"
        );
    }

    /// #546 review round 3: `render_text_field` must resolve the idle
    /// fill's correction against the real ambient backdrop this field
    /// paints on top of (`WgpuRenderCtx::current_background` — the same
    /// cascade `render_card`/`render_view` already maintain for
    /// disabled-dimming, #506) rather than a single hardcoded token. A
    /// bare-page `TextField` and one nested in a `Card` are both real,
    /// valid shadcn placements that legitimately paint at *different*
    /// pixel values — a translucent `dark:bg-input/30` fill composites
    /// with whatever is actually behind it — so collapsing both to one
    /// fixed backdrop is wrong for whichever placement that guess
    /// doesn't match. Exactly the regression a fresh review caught in an
    /// earlier round of this fix: hardcoding `tokens.surface` (round 2,
    /// correct for the bare-page case) broke the `Card`-nested case
    /// (`examples/showcase-common`'s own `text_field_section()` gallery),
    /// which a hardcoded `tokens.card_fill` (round 1) had gotten right —
    /// each hardcoded guess fixes one placement by breaking the other.
    #[test]
    fn text_field_idle_fill_resolves_against_its_real_ambient_backdrop_page_vs_card() {
        // #549: a translucent `dark:bg-input/30` fill only exists on the
        // dark palette — the light default's idle fill is flatly
        // transparent against any backdrop, which can't exercise this.
        let theme = WgpuTheme::dark();
        let page_core = CoreMikui::new().child(mikui_core::components::TextField::new("hi"));
        let card_core =
            CoreMikui::new().child(Card::new().child(mikui_core::components::TextField::new("hi")));

        let last_fill = |out: &WalkOutput| -> Color {
            out.scene
                .primitives
                .iter()
                .filter_map(|p| match p {
                    Primitive::Quad(q) => Some(q.fill),
                    _ => None,
                })
                .next_back()
                .expect("must paint a quad")
        };
        let page_fill = last_fill(&walk_with_theme(&page_core, theme));
        let card_fill = last_fill(&walk_with_theme(&card_core, theme));
        let page_backdrop = Color {
            a: 1.0,
            ..theme.tokens.surface
        };
        // Calls `render_card`'s own real cascade function directly (#533:
        // now folds in `card_elevated()`'s shadow too — see
        // `card_ambient_background`'s own doc), rather than a hand-
        // duplicated mirror of its old formula that this fix would
        // otherwise silently leave stale.
        let card_backdrop = card_ambient_background(
            theme.tokens.card_fill,
            theme.card_elevated().shadow,
            page_backdrop,
            BlendSpace::Linear,
        );

        let expected_page_fill = theme
            .input_for_viewport_and_blend_space(false, 800.0, BlendSpace::Linear, page_backdrop)
            .fill;
        let expected_card_fill = theme
            .input_for_viewport_and_blend_space(false, 800.0, BlendSpace::Linear, card_backdrop)
            .fill;

        assert_eq!(
            page_fill, expected_page_fill,
            "a bare-page TextField must resolve its idle fill against the page backdrop"
        );
        assert_eq!(
            card_fill, expected_card_fill,
            "a Card-nested TextField must resolve its idle fill against the Card's own \
             real, composited backdrop, not the page's"
        );
        assert_ne!(
            page_fill, card_fill,
            "the two placements must paint visibly different fills — the whole point of \
             threading the real ambient backdrop through instead of hardcoding one"
        );
    }

    /// The caret additionally requires `WalkOptions::caret_visible` (#351)
    /// — a focused field with the blink phase currently "off" paints no
    /// caret, the same box-only output as an unfocused field. Distinct
    /// from `caret_paints_only_while_the_field_is_focused`: that test
    /// covers the `focused` axis, this one the blink-phase axis built on
    /// top of it.
    #[test]
    fn caret_hides_while_focused_but_the_blink_phase_is_off() {
        let mut core = CoreMikui::new().child(mikui_core::components::TextField::new("hi"));
        let field = texts_first_node(&core);
        core.tree_mut().focus_text_field(field);

        let registry = WgpuRendererRegistry::with_defaults();
        let text_system = BitmapTextSystem::new();
        let options = WalkOptions {
            viewport: Size::new(800.0, 600.0),
            theme: WgpuTheme::default(),
            text_system: &text_system,
            slug_font_id: None,
            slug_font_id_bold: None,
            slug_font_id_medium: None,
            caret_visible: false,
            focus_ring_fade_delta: 1.0,
            scroll_offsets: &HashMap::new(),
            hovered_node: None,
            armed_node: None,
            focused_node: None,
            root_backdrop: None,
            blend_space: BlendSpace::Linear,
        };
        let out = walk_app_tree(core.tree(), &registry, &options).expect("walk");
        let quads = out
            .scene
            .primitives
            .iter()
            .filter(|p| crate::components::input_toast_chrome_tests::input_fill(p).is_some())
            .count();
        assert_eq!(
            quads, 2,
            "a focused field must still omit the caret bar while the blink phase is off \
             (box + the #480 halo ring, no caret)"
        );
    }

    /// #480: a focused field additively halos its own edge — a second
    /// `Quad` outside the field's own box — mirroring
    /// `focused_node_paints_the_buttons_focus_ring`'s acceptance for
    /// `Button`. An unfocused field never emits it.
    #[test]
    fn text_field_focus_ring_only_renders_when_focused() {
        let mut core = CoreMikui::new().child(mikui_core::components::TextField::new("hi"));
        let field = texts_first_node(&core);

        let unfocused_out = walk(&core);
        let box_rect = unfocused_out.hit_tests[0].rect;

        core.tree_mut().focus_text_field(field);
        let focused_out = walk(&core);

        let ring = focused_out
            .scene
            .primitives
            .iter()
            .find_map(|p| match p {
                Primitive::Quad(q) if q.rect != box_rect && q.fill == Color::TRANSPARENT => {
                    Some(*q)
                }
                _ => None,
            })
            .expect("focused field must emit a ring Quad outside its own rect");
        assert!(
            ring.rect.origin.x < box_rect.origin.x && ring.rect.origin.y < box_rect.origin.y,
            "the ring must be outset from the field, not drawn on top of it"
        );
        assert!(ring.stroke.is_some(), "the ring must stroke");

        let unfocused_has_ring = unfocused_out
            .scene
            .primitives
            .iter()
            .any(|p| matches!(p, Primitive::Quad(q) if q.rect != box_rect && q.fill == Color::TRANSPARENT));
        assert!(
            !unfocused_has_ring,
            "an unfocused field must never emit the halo ring"
        );
    }

    /// #480/#394: a focused *invalid* field's ring tints `destructive` at
    /// [`crate::theme::ThemeTokens::input_invalid_focus_ring_alpha`], not
    /// the ordinary `--ring` color a valid focused field's ring uses —
    /// shadcn's `aria-invalid:ring-destructive/20` convention, distinct
    /// from the destructive *border* `invalid_text_field_uses_the_
    /// destructive_stroke_color` already covers (that one applies
    /// regardless of focus; this is the additive ring, focus-only).
    #[test]
    fn text_field_focus_ring_tints_destructive_when_invalid() {
        fn focused_ring_stroke(core: &mut CoreMikui) -> Stroke {
            let field = texts_first_node(core);
            core.tree_mut().focus_text_field(field);
            let out = walk(core);
            let box_rect = out.hit_tests[0].rect;
            out.scene
                .primitives
                .iter()
                .find_map(|p| match p {
                    Primitive::Quad(q) if q.rect != box_rect && q.fill == Color::TRANSPARENT => {
                        q.stroke
                    }
                    _ => None,
                })
                .expect("focused field must emit a ring")
        }

        let mut valid_core = CoreMikui::new().child(mikui_core::components::TextField::new("hi"));
        let valid_ring = focused_ring_stroke(&mut valid_core);

        let mut invalid_core =
            CoreMikui::new().child(mikui_core::components::TextField::new("hi").invalid(true));
        let invalid_ring = focused_ring_stroke(&mut invalid_core);

        // CSS mixes the halo with the page in sRGB; `walk` paints a linear
        // target, so the ring is solved for it.
        let theme = WgpuTheme::default();
        let page = seed_ambient_background(&theme, None);
        let solved = |color| crate::components::halo_color(color, page, BlendSpace::Linear);
        assert_eq!(
            valid_ring.color,
            solved(
                theme
                    .tokens
                    .primary_ring
                    .multiply_alpha(FOCUS_RING_HALO_ALPHA)
            ),
            "a valid focused field's ring must tint the ordinary --ring color"
        );
        assert_eq!(
            invalid_ring.color,
            solved(
                theme
                    .tokens
                    .destructive
                    .multiply_alpha(theme.tokens.input_invalid_focus_ring_alpha)
            ),
            "an invalid focused field's ring must tint destructive instead, \
             matching shadcn's aria-invalid:ring-destructive/20, scaling \
             destructive's own alpha rather than replacing it outright"
        );
    }

    /// #489 review: the invalid ring must *scale* `destructive`'s own
    /// alpha (`multiply_alpha`), not replace it outright (`with_alpha`) —
    /// a regression the reviewer caught by setting a token's alpha to
    /// `0.0`: a `with_alpha`-based halo still painted at roughly half
    /// opacity (`FOCUS_RING_HALO_ALPHA`/`input_invalid_focus_ring_alpha`),
    /// as if the token's own transparency didn't exist, instead of a
    /// fully transparent (invisible) ring. Covers both the valid (`--ring`)
    /// and invalid (`destructive`) tint paths, since both read through the
    /// same `emit_focus_ring` call.
    #[test]
    fn text_field_focus_ring_respects_a_fully_transparent_ring_token() {
        fn focused_ring_alpha(core: &mut CoreMikui, theme: WgpuTheme) -> f32 {
            let field = texts_first_node(core);
            core.tree_mut().focus_text_field(field);
            let box_rect = walk(core).hit_tests[0].rect;

            let registry = WgpuRendererRegistry::with_defaults();
            let text_system = BitmapTextSystem::new();
            let options = WalkOptions {
                viewport: Size::new(800.0, 600.0),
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
            let out = walk_app_tree(core.tree(), &registry, &options).expect("walk");
            out.scene
                .primitives
                .iter()
                .find_map(|p| match p {
                    Primitive::Quad(q) if q.rect != box_rect && q.fill == Color::TRANSPARENT => {
                        q.stroke
                    }
                    _ => None,
                })
                .expect("focused field must emit a ring")
                .color
                .a
        }

        let mut valid_theme = WgpuTheme::default();
        valid_theme.tokens.primary_ring = valid_theme.tokens.primary_ring.with_alpha(0.0);
        let mut valid_core = CoreMikui::new().child(mikui_core::components::TextField::new("hi"));
        assert_eq!(
            focused_ring_alpha(&mut valid_core, valid_theme),
            0.0,
            "a fully transparent primary_ring must still produce a fully \
             transparent ring, not ~50% opaque"
        );

        let mut invalid_theme = WgpuTheme::default();
        invalid_theme.tokens.destructive = invalid_theme.tokens.destructive.with_alpha(0.0);
        let mut invalid_core =
            CoreMikui::new().child(mikui_core::components::TextField::new("hi").invalid(true));
        assert_eq!(
            focused_ring_alpha(&mut invalid_core, invalid_theme),
            0.0,
            "a fully transparent destructive token must still produce a \
             fully transparent invalid ring, not ~{}% opaque",
            invalid_theme.tokens.input_invalid_focus_ring_alpha * 100.0
        );
    }

    /// #480: the halo ring fades in after the border-color switch
    /// (#461) rather than snapping to full alpha the instant focus lands
    /// — `0.0` must paint it fully transparent (same as not emitting a
    /// ring at all, visually), `1.0` the full `FOCUS_RING_HALO_ALPHA`, and
    /// a midpoint strictly between the two.
    #[test]
    fn text_field_focus_ring_alpha_scales_with_fade_delta() {
        let mut core = CoreMikui::new().child(mikui_core::components::TextField::new("hi"));
        let field = texts_first_node(&core);
        core.tree_mut().focus_text_field(field);
        let box_rect = walk(&core).hit_tests[0].rect;

        let ring_alpha_at = |delta: f32| {
            let registry = WgpuRendererRegistry::with_defaults();
            let text_system = BitmapTextSystem::new();
            let options = WalkOptions {
                viewport: Size::new(800.0, 600.0),
                theme: WgpuTheme::default(),
                text_system: &text_system,
                slug_font_id: None,
                slug_font_id_bold: None,
                slug_font_id_medium: None,
                caret_visible: true,
                focus_ring_fade_delta: delta,
                scroll_offsets: &HashMap::new(),
                hovered_node: None,
                armed_node: None,
                focused_node: None,
                root_backdrop: None,
                blend_space: BlendSpace::Linear,
            };
            let out = walk_app_tree(core.tree(), &registry, &options).expect("walk");
            out.scene
                .primitives
                .iter()
                .find_map(|p| match p {
                    Primitive::Quad(q) if q.rect != box_rect && q.fill == Color::TRANSPARENT => {
                        q.stroke
                    }
                    _ => None,
                })
                .expect("focused field must emit a ring")
                .color
                .a
        };

        assert_eq!(
            ring_alpha_at(0.0),
            0.0,
            "delta 0.0 is the fade's start: fully transparent"
        );
        let full_alpha = ring_alpha_at(1.0);
        assert!(full_alpha > 0.0, "delta 1.0 must paint a visible ring");
        let mid_alpha = ring_alpha_at(0.5);
        assert!(mid_alpha > 0.0 && mid_alpha < full_alpha);
    }

    /// #351 regression: before the walker's `NodeKind::TextField` arm
    /// poisoned caching for the currently-focused field,
    /// `walk_app_tree_cached` would splice the first-cached caret
    /// visibility back in on every later call with the same
    /// `subtree_revision`/`rect`/`foreground` — exactly the state a blink
    /// timer produces frame to frame (nothing in the tree itself changes,
    /// only `WalkOptions::caret_visible`) — silently freezing the caret
    /// instead of letting it blink.
    #[test]
    fn focused_field_caret_blink_is_never_served_stale_from_the_cache() {
        let mut core = CoreMikui::new().child(mikui_core::components::TextField::new("hi"));
        let field = texts_first_node(&core);
        core.tree_mut().focus_text_field(field);

        let registry = WgpuRendererRegistry::with_defaults();
        let text_system = BitmapTextSystem::new();
        let mut cache = WalkCache::new();

        let visible_options = WalkOptions {
            viewport: Size::new(800.0, 600.0),
            theme: WgpuTheme::default(),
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
        let (visible_out, _) =
            walk_app_tree_cached(core.tree(), &registry, &visible_options, &mut cache)
                .expect("walk (visible)");
        let visible_quads = visible_out
            .scene
            .primitives
            .iter()
            .filter(|p| matches!(p, Primitive::Quad(_)))
            .count();

        let hidden_options = WalkOptions {
            caret_visible: false,
            focus_ring_fade_delta: 1.0,
            ..visible_options
        };
        let (hidden_out, _) =
            walk_app_tree_cached(core.tree(), &registry, &hidden_options, &mut cache)
                .expect("walk (hidden)");
        let hidden_quads = hidden_out
            .scene
            .primitives
            .iter()
            .filter(|p| matches!(p, Primitive::Quad(_)))
            .count();

        assert_eq!(
            visible_quads,
            hidden_quads + 1,
            "toggling caret_visible across two cached walks of the same \
             unchanged tree must still toggle the painted caret bar, not \
             replay the first walk's cached primitives"
        );
    }

    /// #457 analogue of the #351 regression just above: a focused field's
    /// `stats.saw_custom = true` guard (added for the caret blink) must
    /// also cover `focus_ring_fade_delta` — the fade's own mix factor
    /// changes every tick the same way the blink phase does, with nothing
    /// in the tree itself dirtying.
    #[test]
    fn focus_ring_fade_is_never_served_stale_from_the_cache() {
        let mut core = CoreMikui::new().child(mikui_core::components::TextField::new("hi"));
        let field = texts_first_node(&core);
        core.tree_mut().focus_text_field(field);

        let registry = WgpuRendererRegistry::with_defaults();
        let text_system = BitmapTextSystem::new();
        let mut cache = WalkCache::new();

        let idle_delta_options = WalkOptions {
            viewport: Size::new(800.0, 600.0),
            theme: WgpuTheme::default(),
            text_system: &text_system,
            slug_font_id: None,
            slug_font_id_bold: None,
            slug_font_id_medium: None,
            caret_visible: true,
            focus_ring_fade_delta: 0.0,
            scroll_offsets: &HashMap::new(),
            hovered_node: None,
            armed_node: None,
            focused_node: None,
            root_backdrop: None,
            blend_space: BlendSpace::Linear,
        };
        let (idle_out, _) =
            walk_app_tree_cached(core.tree(), &registry, &idle_delta_options, &mut cache)
                .expect("walk (delta 0.0)");
        let focused_delta_options = WalkOptions {
            focus_ring_fade_delta: 1.0,
            ..idle_delta_options
        };
        let (focused_out, _) =
            walk_app_tree_cached(core.tree(), &registry, &focused_delta_options, &mut cache)
                .expect("walk (delta 1.0)");
        assert_ne!(
            idle_out.scene.primitives, focused_out.scene.primitives,
            "changing halo progress must repaint the ring through the cache"
        );
    }

    /// #351 core regression: before real glyph measurement, the caret
    /// advanced by a flat `font_size_px * 0.5` per char regardless of
    /// which characters were actually typed, so four narrow "i"s and four
    /// wide "m"s landed the caret at the exact same x. Against a real
    /// proportional face (Abel, via Slug), they must not — mirrors
    /// `button_measurement_honors_the_selected_slug_font_not_bitmap_metrics`'s
    /// fixture setup.
    #[cfg(all(not(target_arch = "wasm32"), feature = "slug"))]
    #[test]
    fn caret_measurement_honors_the_selected_slug_font_not_a_flat_per_char_guess() {
        use mikui_text::CompositeTextSystem;

        // Abel (Google Fonts, SIL Open Font License 1.1) — test-only
        // fixture, never bundled into this crate's shipped (non-test) code.
        const ABEL: &[u8] = include_bytes!("../../text/tests/fixtures/abel/Abel-Regular.ttf");

        let mut text_system = CompositeTextSystem::new();
        let font_id = text_system
            .register_sfnt_face(std::sync::Arc::from(ABEL.to_vec().into_boxed_slice()), 0)
            .expect("Abel registers");
        let registry = WgpuRendererRegistry::with_defaults();

        let caret_x_for = |value: &str| -> f32 {
            let mut core = CoreMikui::new().child(mikui_core::components::TextField::new(value));
            let field = texts_first_node(&core);
            core.tree_mut().focus_text_field(field);
            let options = WalkOptions {
                viewport: Size::new(800.0, 600.0),
                theme: WgpuTheme::default(),
                text_system: &text_system,
                slug_font_id: Some(font_id),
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
            let out = walk_app_tree(core.tree(), &registry, &options).expect("walk");
            out.scene
                .primitives
                .iter()
                .filter_map(|p| match p {
                    Primitive::Quad(q) if q.rect.size.width <= 1.5 => Some(q.rect.origin.x),
                    _ => None,
                })
                .next_back()
                .expect("caret quad present")
        };

        let narrow_end = caret_x_for("iiii");
        let wide_end = caret_x_for("mmmm");

        assert!(
            wide_end > narrow_end,
            "real glyph measurement must place the caret further right \
             after four wide 'm's than after four narrow 'i's \
             (narrow={narrow_end}, wide={wide_end})"
        );
    }

    /// Disabled chrome keeps one inert silhouette in paint order, without
    /// the active button's expanded touch target.
    #[test]
    fn disabled_button_paints_dimmed_chrome_and_registers_a_blocker() {
        let idle = CoreMikui::new().child(
            Button::new("Save")
                .variant(ButtonVariant::Primary)
                .on_press(|| {}),
        );
        let idle_out = walk(&idle);
        let idle_quad = idle_out
            .scene
            .primitives
            .iter()
            .find_map(|p| match p {
                Primitive::Quad(q) => Some(*q),
                _ => None,
            })
            .expect("idle button must paint a quad");

        let disabled = CoreMikui::new().child(
            Button::new("Save")
                .variant(ButtonVariant::Primary)
                .on_press(|| {})
                .disabled(true),
        );
        let disabled_out = walk(&disabled);
        let disabled_quad = disabled_out
            .scene
            .primitives
            .iter()
            .find_map(|p| match p {
                Primitive::Quad(q) => Some(*q),
                _ => None,
            })
            .expect("disabled button must still paint a quad");

        assert_ne!(
            idle_quad.fill, disabled_quad.fill,
            "disabled must dim the button's fill"
        );
        assert_eq!(disabled_out.hit_tests.len(), 1);
        let blocker = disabled_out.hit_tests[0].clone();
        assert!(blocker.disabled);
        assert_eq!(blocker.action, None);
        assert_eq!(blocker.rect, disabled_quad.rect);
        assert_eq!(blocker.corner_radii, disabled_quad.corner_radii);
        assert!(
            !idle_out.hit_tests.is_empty(),
            "sanity: the idle twin must still register hit entries"
        );
    }

    /// #533: a disabled button walked with disabled-layer support pushes a
    /// `PushLayer`/`PopLayer` span around its chrome,
    /// painted at the *enabled*-look (undimmed) colors, instead of baking
    /// a dimmed color into the Quad/Text directly — the structural fix
    /// this issue's own "Corrected model" section proposes. The hit-test
    /// blocker (no `action`, `disabled: true`) is unaffected either way —
    /// same assertion as the un-layered twin above.
    #[test]
    fn disabled_button_pushes_an_offscreen_layer_when_the_pipeline_supports_it() {
        let idle = CoreMikui::new().child(
            Button::new("Save")
                .variant(ButtonVariant::Primary)
                .on_press(|| {}),
        );
        let idle_quad = walk(&idle)
            .scene
            .primitives
            .iter()
            .find_map(|p| match p {
                Primitive::Quad(q) => Some(*q),
                _ => None,
            })
            .expect("idle button must paint a quad");

        let disabled = CoreMikui::new().child(
            Button::new("Save")
                .variant(ButtonVariant::Primary)
                .on_press(|| {})
                .disabled(true),
        );
        let registry = WgpuRendererRegistry::with_defaults();
        let text_system = BitmapTextSystem::new();
        let options = WalkOptions {
            viewport: Size::new(800.0, 600.0),
            theme: WgpuTheme::default(),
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
        let (out, _) = walk_app_tree_inner(
            WalkTree::Read(disabled.tree()),
            &registry,
            &options,
            None,
            true,
            None,
        )
        .expect("walk");

        let primitives = &out.scene.primitives;
        let push_at = primitives
            .iter()
            .position(|p| matches!(p, Primitive::PushLayer(_)))
            .expect("supports_disabled_layers must push a PushLayer marker");
        let pop_at = primitives
            .iter()
            .position(|p| matches!(p, Primitive::PopLayer))
            .expect("every PushLayer must have a matching PopLayer");
        assert!(
            push_at < pop_at,
            "PushLayer must precede its own PopLayer, not the reverse"
        );

        let quad = primitives[push_at + 1..pop_at]
            .iter()
            .find_map(|p| match p {
                Primitive::Quad(q) => Some(*q),
                _ => None,
            })
            .expect("the layer span must carry the button's own Quad");
        assert_eq!(
            quad.fill, idle_quad.fill,
            "the layer's child Quad must paint the undimmed, enabled-look fill — \
             dimming happens once, in the compositor, not baked in here too"
        );
        assert!(
            primitives[push_at + 1..pop_at]
                .iter()
                .any(|p| matches!(p, Primitive::Text(_))),
            "the layer span must carry the button's own label Text"
        );

        assert_eq!(out.hit_tests.len(), 1);
        let blocker = &out.hit_tests[0];
        assert!(blocker.disabled);
        assert_eq!(blocker.action, None);
    }

    /// #533 review round 9: a disabled button's `PushLayer` marker must
    /// cover the label's own `label_rect`, not just the button's layout
    /// `rect` — the review's own reported bug. A custom theme with
    /// `button_height` far smaller than the label's `line_height_px`
    /// (default font, so the glyphs themselves are unaffected — only the
    /// *line box* they're centered in grows past the shrunk button) makes
    /// `render_button`'s own `label_rect` extend symmetrically above and
    /// below `rect` by `(label_height - rect.height) / 2` each side (see
    /// `render_button`'s own `label_rect` formula: it centers a
    /// `label_height`-tall box in `rect`, which goes negative-offset
    /// exactly when `label_height > rect.height`). Before this fix,
    /// `push_layer(rect)` sized the compositor's own scissor
    /// (`render::layer_scissor`) to `rect` alone (+1 physical pixel) —
    /// anything the label painted outside that never reached the
    /// composited frame. This test pins the walker-level half of the fix
    /// directly: the real marker rect from a real walk must be a superset
    /// of the real `label_rect`'s bounds. The full pixel-level half (does
    /// the compositor itself actually preserve ink out there once the
    /// scissor covers it) is `disabled_layer::tests::gpu`'s own
    /// `composite_preserves_a_disabled_buttons_overflowing_label_ink`
    /// GPU test, which this one can't reach without a real adapter.
    #[test]
    fn disabled_buttons_push_layer_marker_covers_a_label_overflowing_a_shrunk_button_rect() {
        let mut theme = WgpuTheme::default();
        theme.tokens.spacing.button_height = 4.0;
        let idle_style = theme.button_style(ThemeButtonVariant::Default, ButtonSize::Default);
        let label_height = idle_style.label_style.line_height_px;
        assert!(
            label_height > theme.tokens.spacing.button_height,
            "sanity: this test only exercises the reported regression if the \
             label's own line height ({label_height}) really does exceed the \
             shrunk button_height ({})",
            theme.tokens.spacing.button_height
        );

        let disabled = CoreMikui::new().child(
            Button::new("Save")
                .variant(ButtonVariant::Primary)
                .on_press(|| {})
                .disabled(true),
        );
        let registry = WgpuRendererRegistry::with_defaults();
        let text_system = BitmapTextSystem::new();
        let options = WalkOptions {
            viewport: Size::new(800.0, 600.0),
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
        let (out, _) = walk_app_tree_inner(
            WalkTree::Read(disabled.tree()),
            &registry,
            &options,
            None,
            true,
            None,
        )
        .expect("walk");

        let primitives = &out.scene.primitives;
        let push_at = primitives
            .iter()
            .position(|p| matches!(p, Primitive::PushLayer(_)))
            .expect("supports_disabled_layers must push a PushLayer marker");
        let Primitive::PushLayer(marker) = &primitives[push_at] else {
            unreachable!("position() already matched a PushLayer here");
        };
        let pop_at = primitives
            .iter()
            .position(|p| matches!(p, Primitive::PopLayer))
            .expect("every PushLayer must have a matching PopLayer");

        let label_rect = primitives[push_at + 1..pop_at]
            .iter()
            .find_map(|p| match p {
                Primitive::Text(t) => Some(t.rect),
                _ => None,
            })
            .expect("the layer span must carry the button's own label Text");
        assert_eq!(
            label_rect.size.height, label_height,
            "sanity: label_rect's own height must really reflect the themed \
             line height, not have been silently clamped down to the shrunk \
             button rect somewhere upstream of this assertion"
        );

        let layer_rect = marker.rect;
        assert!(
            layer_rect.origin.y <= label_rect.origin.y
                && layer_rect.origin.x <= label_rect.origin.x
                && layer_rect.height_end() >= label_rect.height_end()
                && layer_rect.width_end() >= label_rect.width_end(),
            "the PushLayer marker's own rect ({layer_rect:?}) must fully \
             contain the label's own rect ({label_rect:?}) — before this \
             fix it was exactly the button's shrunk layout rect alone, \
             which a tall label's line box reaches well past on both the \
             top and bottom edges"
        );
    }

    #[test]
    fn encoded_disabled_outline_groups_enabled_chrome_and_label() {
        let disabled = CoreMikui::new().child(
            Button::new("Save")
                .variant(ButtonVariant::Outline)
                .on_press(|| {})
                .disabled(true),
        );
        let registry = WgpuRendererRegistry::with_defaults();
        let text_system = BitmapTextSystem::new();
        for mut theme in [WgpuTheme::light(), WgpuTheme::dark()] {
            // A zero hairline token still paints a one-pixel stroke.
            theme.tokens.spacing.stroke_width_hairline = 0.0;
            let style = theme.button_style_for_blend_space(
                ThemeButtonVariant::Outline,
                ButtonSize::Default,
                BlendSpace::SrgbDirect,
                theme.tokens.surface,
            );
            let options = WalkOptions {
                viewport: Size::new(800.0, 600.0),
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
                blend_space: BlendSpace::SrgbDirect,
            };
            let out = walk_app_tree(disabled.tree(), &registry, &options).expect("walk");
            let [Primitive::PushLayer(layer), Primitive::Quad(quad), Primitive::Text(text), Primitive::PopLayer] =
                out.scene.primitives.as_slice()
            else {
                panic!("expected one layer around the Outline quad and label");
            };
            assert_eq!(layer.rect, quad.rect.union(text.rect));
            assert_eq!(quad.fill, style.idle_fill);
            let stroke = quad.stroke.expect("Outline stroke");
            assert_eq!(stroke.color, style.idle_stroke);
            assert_eq!(stroke.width, 1.0);
            assert_eq!(text.style.color, style.idle_label);
        }
    }

    /// #294 acceptance criterion: `mikui-graphics`'s real pointer hover feeds
    /// back into `ResolvedStyle::hover_colors()` for a `Button` at paint
    /// time, mirroring `mikui-console`'s `hover:` treatment (#269).
    #[test]
    fn hover_state_variant_overrides_fill_and_label_only_while_pointer_hovers_it() {
        let find_fill = |out: &WalkOutput| {
            out.scene
                .primitives
                .iter()
                .find_map(|p| match p {
                    Primitive::Quad(q) => Some(q.fill),
                    _ => None,
                })
                .expect("button must paint a quad")
        };

        let core = CoreMikui::new().child(
            Button::new("Save")
                .variant(ButtonVariant::Primary)
                .class("hover:bg-card hover:text-foreground")
                .on_press(|| {}),
        );
        let not_hovered = walk(&core);
        let button_id = not_hovered.hit_tests[0].node;
        let idle_fill = find_fill(&not_hovered);

        let registry = WgpuRendererRegistry::with_defaults();
        let text_system = BitmapTextSystem::new();
        let hovered_options = WalkOptions {
            viewport: Size::new(800.0, 600.0),
            theme: WgpuTheme::default(),
            text_system: &text_system,
            slug_font_id: None,
            slug_font_id_bold: None,
            slug_font_id_medium: None,
            caret_visible: true,
            focus_ring_fade_delta: 1.0,
            scroll_offsets: &HashMap::new(),
            hovered_node: Some(button_id),
            armed_node: None,
            focused_node: None,
            root_backdrop: None,
            blend_space: BlendSpace::Linear,
        };
        let hovered_out =
            walk_app_tree(core.tree(), &registry, &hovered_options).expect("walk hovered");
        let hovered_fill = find_fill(&hovered_out);
        assert_eq!(
            hovered_fill,
            color_role_fill(ColorRole::Card, &WgpuTheme::default()),
            "hover: override must win while the pointer hovers this exact node"
        );
        assert_ne!(
            idle_fill, hovered_fill,
            "the un-hovered walk must keep the idle fill"
        );

        // A hover on some *other* `NodeId` (not this button) must not
        // apply the override — the exact-match condition, not "hover is
        // active anywhere".
        let other_id = NodeId::from_raw(button_id.index().wrapping_add(1), button_id.generation());
        let mismatched_options = WalkOptions {
            hovered_node: Some(other_id),
            armed_node: None,
            focused_node: None,
            ..hovered_options
        };
        let mismatched_out =
            walk_app_tree(core.tree(), &registry, &mismatched_options).expect("walk mismatched");
        assert_eq!(
            find_fill(&mismatched_out),
            idle_fill,
            "hovering a different node must not override this button's fill"
        );
    }

    /// #294: `hover:` never applies to a disabled button, mirroring
    /// `mikui-console`'s rule (`button_styled_content`'s own #245 doc) that
    /// `hover:`/variant styling never wins over the disabled look.
    #[test]
    fn hover_state_variant_never_applies_to_a_disabled_button() {
        let core = CoreMikui::new().child(
            Button::new("Save")
                .variant(ButtonVariant::Primary)
                .class("hover:bg-card hover:text-foreground")
                .disabled(true)
                .on_press(|| {}),
        );
        let plain = walk(&core);
        let button_id = plain.hit_tests[0].node;
        let plain_fill = plain
            .scene
            .primitives
            .iter()
            .find_map(|p| match p {
                Primitive::Quad(q) => Some(q.fill),
                _ => None,
            })
            .expect("disabled button must still paint a quad");

        let registry = WgpuRendererRegistry::with_defaults();
        let text_system = BitmapTextSystem::new();
        let options = WalkOptions {
            viewport: Size::new(800.0, 600.0),
            theme: WgpuTheme::default(),
            text_system: &text_system,
            slug_font_id: None,
            slug_font_id_bold: None,
            slug_font_id_medium: None,
            caret_visible: true,
            focus_ring_fade_delta: 1.0,
            scroll_offsets: &HashMap::new(),
            hovered_node: Some(button_id),
            armed_node: None,
            focused_node: None,
            root_backdrop: None,
            blend_space: BlendSpace::Linear,
        };
        let out = walk_app_tree(core.tree(), &registry, &options).expect("walk");
        let hovered_fill = out
            .scene
            .primitives
            .iter()
            .find_map(|p| match p {
                Primitive::Quad(q) => Some(q.fill),
                _ => None,
            })
            .unwrap();
        assert_eq!(
            hovered_fill, plain_fill,
            "a disabled button's fill must not change even if `ctx.hovered_node` names it"
        );
    }

    /// #366: a button with no `hover:`-styled class (every one of
    /// `showcase-common`'s Primary/Secondary/Destructive/Outline buttons,
    /// per the issue) must still repaint with the variant's `active_*`
    /// tokens while hovered — the whole point of the fix. Pre-#366, such a
    /// button fell straight through to the plain idle look on hover.
    #[test]
    fn hover_with_no_override_falls_back_to_active_fill() {
        let find_fill = |out: &WalkOutput| {
            out.scene
                .primitives
                .iter()
                .find_map(|p| match p {
                    Primitive::Quad(q) => Some(q.fill),
                    _ => None,
                })
                .expect("button must paint a quad")
        };

        let core = CoreMikui::new().child(
            Button::new("Save")
                .variant(ButtonVariant::Primary)
                .on_press(|| {}),
        );
        let not_hovered = walk(&core);
        let button_id = not_hovered.hit_tests[0].node;
        let idle_fill = find_fill(&not_hovered);

        let registry = WgpuRendererRegistry::with_defaults();
        let text_system = BitmapTextSystem::new();
        let options = WalkOptions {
            viewport: Size::new(800.0, 600.0),
            theme: WgpuTheme::default(),
            text_system: &text_system,
            slug_font_id: None,
            slug_font_id_bold: None,
            slug_font_id_medium: None,
            caret_visible: true,
            focus_ring_fade_delta: 1.0,
            scroll_offsets: &HashMap::new(),
            hovered_node: Some(button_id),
            armed_node: None,
            focused_node: None,
            root_backdrop: None,
            blend_space: BlendSpace::Linear,
        };
        let out = walk_app_tree(core.tree(), &registry, &options).expect("walk hovered");
        let hovered_fill = find_fill(&out);
        let theme = WgpuTheme::default();
        let style = theme.button_style(ThemeButtonVariant::Default, ButtonSize::Default);
        assert_eq!(
            hovered_fill, style.active_fill,
            "a button with no hover: override must paint active_fill while hovered"
        );
        assert_ne!(
            idle_fill, hovered_fill,
            "the un-hovered walk must keep the idle fill"
        );
    }

    /// #582: `Command`'s own keyboard `highlighted` index paints the
    /// exact same `active_fill` look hover/armed already get (see
    /// `ButtonColorInput::highlighted`'s own doc for why there's no
    /// fourth distinct color) — otherwise Up/Down would move an entirely
    /// invisible cursor and Enter would confirm an item the user never
    /// saw singled out.
    #[test]
    fn highlighted_node_paints_the_same_fill_hover_falls_back_to() {
        use mikui_core::components::Command;

        // A `Command`'s tree has several quads (the query leaf's own box,
        // plus one per item `Button`) — unlike the single-`Button`
        // fixtures the hover/armed tests above use, `find_map`-ing the
        // first `Quad` in paint order would grab the query leaf's box, not
        // the item's. Match by rect instead, against the target node's own
        // hit-test entry, which is unambiguous regardless of paint order.
        let find_fill = |out: &WalkOutput, target: NodeId| {
            let rect = out
                .hit_tests
                .iter()
                .find(|h| h.node == target)
                .expect("target must have a hit-test entry")
                .rect;
            out.scene
                .primitives
                .iter()
                .find_map(|p| match p {
                    Primitive::Quad(q) if q.rect == rect => Some(q.fill),
                    _ => None,
                })
                .expect("target must paint a quad at its own hit-test rect")
        };

        let core = CoreMikui::new().child(Command::new().item("Apple").item("Banana"));
        // Navigated directly off the tree (root -> Command's own `View`
        // wrapper -> its children: the query leaf at index 0, "Apple"'s
        // `Button` at index 1) rather than guessed from hit-test order,
        // which `measure_custom`'s query-leaf-first lowering already
        // fixes but is still an assumption worth not relying on twice.
        let wrapper_id = core.tree().get(core.tree().root()).unwrap().children[0];
        let children = &core.tree().get(wrapper_id).unwrap().children;
        let query_id = children[0];
        let apple_id = children[1];

        let not_highlighted = walk(&core);
        let idle_fill = find_fill(&not_highlighted, apple_id);

        let registry = WgpuRendererRegistry::with_defaults();
        let text_system = BitmapTextSystem::new();
        let highlighted_options = WalkOptions {
            viewport: Size::new(800.0, 600.0),
            theme: WgpuTheme::default(),
            text_system: &text_system,
            slug_font_id: None,
            slug_font_id_bold: None,
            slug_font_id_medium: None,
            caret_visible: true,
            focus_ring_fade_delta: 1.0,
            scroll_offsets: &HashMap::new(),
            hovered_node: None,
            armed_node: None,
            focused_node: Some(query_id),
            root_backdrop: None,
            blend_space: BlendSpace::Linear,
        };
        let highlighted_out =
            walk_app_tree(core.tree(), &registry, &highlighted_options).expect("walk highlighted");
        let highlighted_fill = find_fill(&highlighted_out, apple_id);

        // Compared against a real `hovered_node` walk of the exact same
        // node, rather than a separately recomputed theme color — `Ghost`
        // fills are translucent and composite against the real backdrop
        // (see `resolve_button_colors`'s own doc), so re-deriving the
        // expected color by hand here would just re-implement that
        // compositing and risk silently drifting from it.
        let hovered_options = WalkOptions {
            hovered_node: Some(apple_id),
            focused_node: None,
            ..highlighted_options
        };
        let hovered_out =
            walk_app_tree(core.tree(), &registry, &hovered_options).expect("walk hovered");
        let hovered_fill = find_fill(&hovered_out, apple_id);

        assert_eq!(
            highlighted_fill, hovered_fill,
            "a command's own highlighted item must paint the same look hover falls back to"
        );
        assert_ne!(
            idle_fill, highlighted_fill,
            "the un-highlighted walk must keep the idle fill"
        );
    }

    /// #366 review round 1: a button can only become armed (pressed) while
    /// the cursor is over it, so a class-declared `hover:` override must
    /// keep winning even once the button is also armed — pressing must
    /// never silently drop the author's explicit hover color in favor of
    /// the built-in `active_fill`. This is the exact regression the
    /// reviewer found: the pre-fix precedence checked `armed_node` before
    /// `hovered_node`'s override, so a `hover:`-styled button lost its
    /// authored colors the instant it was pressed.
    #[test]
    fn armed_button_keeps_a_hover_override_while_pressed() {
        let core = CoreMikui::new().child(
            Button::new("Save")
                .variant(ButtonVariant::Primary)
                .class("hover:bg-card hover:text-foreground")
                .on_press(|| {}),
        );
        let base = walk(&core);
        let button_id = base.hit_tests[0].node;

        let registry = WgpuRendererRegistry::with_defaults();
        let text_system = BitmapTextSystem::new();
        let options = WalkOptions {
            viewport: Size::new(800.0, 600.0),
            theme: WgpuTheme::default(),
            text_system: &text_system,
            slug_font_id: None,
            slug_font_id_bold: None,
            slug_font_id_medium: None,
            caret_visible: true,
            focus_ring_fade_delta: 1.0,
            scroll_offsets: &HashMap::new(),
            hovered_node: Some(button_id),
            armed_node: Some(button_id),
            focused_node: None,
            root_backdrop: None,
            blend_space: BlendSpace::Linear,
        };
        let out = walk_app_tree(core.tree(), &registry, &options).expect("walk armed");
        let fill = out
            .scene
            .primitives
            .iter()
            .find_map(|p| match p {
                Primitive::Quad(q) => Some(q.fill),
                _ => None,
            })
            .expect("button must paint a quad");
        let theme = WgpuTheme::default();
        let style = theme.button_style(ThemeButtonVariant::Default, ButtonSize::Default);
        assert_eq!(
            fill,
            color_role_fill(ColorRole::Card, &theme),
            "the hover: override's `bg-card` must still apply while the hovered button is armed"
        );
        assert_ne!(
            fill, style.active_fill,
            "armed must not silently drop a class-declared hover: override in favor of active_fill"
        );
    }

    /// #366: a button that is armed but has drifted off its own hit region
    /// (e.g. dragged away without releasing) is no longer `hovered_node`,
    /// so there is no `hover:` override to consult at all — `armed_node`
    /// alone must still select `active_*` over the plain idle look.
    #[test]
    fn armed_but_not_hovered_still_uses_active_fill() {
        let core = CoreMikui::new().child(
            Button::new("Save")
                .variant(ButtonVariant::Primary)
                .class("hover:bg-card hover:text-foreground")
                .on_press(|| {}),
        );
        let base = walk(&core);
        let button_id = base.hit_tests[0].node;

        let registry = WgpuRendererRegistry::with_defaults();
        let text_system = BitmapTextSystem::new();
        let options = WalkOptions {
            viewport: Size::new(800.0, 600.0),
            theme: WgpuTheme::default(),
            text_system: &text_system,
            slug_font_id: None,
            slug_font_id_bold: None,
            slug_font_id_medium: None,
            caret_visible: true,
            focus_ring_fade_delta: 1.0,
            scroll_offsets: &HashMap::new(),
            hovered_node: None,
            armed_node: Some(button_id),
            focused_node: None,
            root_backdrop: None,
            blend_space: BlendSpace::Linear,
        };
        let out = walk_app_tree(core.tree(), &registry, &options).expect("walk armed-not-hovered");
        let fill = out
            .scene
            .primitives
            .iter()
            .find_map(|p| match p {
                Primitive::Quad(q) => Some(q.fill),
                _ => None,
            })
            .expect("button must paint a quad");
        let theme = WgpuTheme::default();
        let style = theme.button_style(ThemeButtonVariant::Default, ButtonSize::Default);
        assert_eq!(
            fill, style.active_fill,
            "armed-but-not-hovered must still paint active_fill — there is no hover: override to consult"
        );
    }

    /// #366: a disabled button never paints the pressed look, mirroring the
    /// existing `hover_state_variant_never_applies_to_a_disabled_button`
    /// guarantee for `armed_node` too.
    #[test]
    fn disabled_button_ignores_armed_node() {
        let core = CoreMikui::new().child(
            Button::new("Save")
                .variant(ButtonVariant::Primary)
                .disabled(true)
                .on_press(|| {}),
        );
        let plain = walk(&core);
        let button_id = plain.hit_tests[0].node;
        let plain_fill = plain
            .scene
            .primitives
            .iter()
            .find_map(|p| match p {
                Primitive::Quad(q) => Some(q.fill),
                _ => None,
            })
            .expect("disabled button must still paint a quad");

        let registry = WgpuRendererRegistry::with_defaults();
        let text_system = BitmapTextSystem::new();
        let options = WalkOptions {
            viewport: Size::new(800.0, 600.0),
            theme: WgpuTheme::default(),
            text_system: &text_system,
            slug_font_id: None,
            slug_font_id_bold: None,
            slug_font_id_medium: None,
            caret_visible: true,
            focus_ring_fade_delta: 1.0,
            scroll_offsets: &HashMap::new(),
            hovered_node: None,
            armed_node: Some(button_id),
            focused_node: None,
            root_backdrop: None,
            blend_space: BlendSpace::Linear,
        };
        let out = walk_app_tree(core.tree(), &registry, &options).expect("walk");
        let armed_fill = out
            .scene
            .primitives
            .iter()
            .find_map(|p| match p {
                Primitive::Quad(q) => Some(q.fill),
                _ => None,
            })
            .unwrap();
        assert_eq!(
            armed_fill, plain_fill,
            "a disabled button's fill must not change even if `ctx.armed_node` names it"
        );
    }

    /// #388: an enabled, focused button must paint exactly one extra
    /// `Quad` — the outset, transparent-fill, stroke-only focus ring
    /// `components::button::emit_focus_ring` already renders for the
    /// standalone `button_with`'s own `focused` flag — mirroring that
    /// module's own `focus_ring_only_renders_when_focused_is_true` test,
    /// but driven by the real `ctx.focused_node` signal `render_button`
    /// now reads instead of a caller-supplied bool.
    #[test]
    fn focused_node_paints_the_buttons_focus_ring() {
        fn quad_count(out: &WalkOutput) -> usize {
            out.scene
                .primitives
                .iter()
                .filter(|p| matches!(p, Primitive::Quad(_)))
                .count()
        }

        let core = CoreMikui::new().child(
            Button::new("Save")
                .variant(ButtonVariant::Primary)
                .on_press(|| {}),
        );
        let plain = walk(&core);
        let button_id = plain.hit_tests[0].node;
        let button_rect = plain.hit_tests[0].rect;

        let registry = WgpuRendererRegistry::with_defaults();
        let text_system = BitmapTextSystem::new();
        let options = WalkOptions {
            viewport: Size::new(800.0, 600.0),
            theme: WgpuTheme::default(),
            text_system: &text_system,
            slug_font_id: None,
            slug_font_id_bold: None,
            slug_font_id_medium: None,
            caret_visible: true,
            focus_ring_fade_delta: 1.0,
            scroll_offsets: &HashMap::new(),
            hovered_node: None,
            armed_node: None,
            focused_node: Some(button_id),
            root_backdrop: None,
            blend_space: BlendSpace::Linear,
        };
        let focused = walk_app_tree(core.tree(), &registry, &options).expect("walk");

        assert_eq!(
            quad_count(&focused),
            quad_count(&plain) + 1,
            "a focused button must emit exactly one extra Quad for the ring"
        );
        let ring = focused
            .scene
            .primitives
            .iter()
            .find_map(|p| match p {
                Primitive::Quad(q) if q.rect != button_rect => Some(q),
                _ => None,
            })
            .expect("focused button must emit a ring Quad outside its own rect");
        assert!(
            ring.rect.origin.x < button_rect.origin.x && ring.rect.origin.y < button_rect.origin.y,
            "the ring must be outset from the button, not drawn on top of it"
        );
        assert_eq!(ring.fill, Color::TRANSPARENT, "the ring must not fill");
        assert!(ring.stroke.is_some(), "the ring must stroke");

        // #480's own acceptance: keyboard focus with nothing hovered or
        // armed must leave the button's own chrome fill unchanged — an
        // additive ring alongside it, never a swap to a different fill.
        let theme = WgpuTheme::default();
        let style = theme.button_style(ThemeButtonVariant::Default, ButtonSize::Default);
        let chrome_fill = focused
            .scene
            .primitives
            .iter()
            .find_map(|p| match p {
                Primitive::Quad(q) if q.rect == button_rect => Some(q.fill),
                _ => None,
            })
            .expect("focused button must still paint its own chrome quad");
        assert_eq!(
            chrome_fill, style.idle_fill,
            "keyboard focus alone (no hover/armed) must leave the button's \
             own fill at its plain idle look (#480)"
        );
    }

    /// Review (#672 round 4): `AlertDialogTriggerRenderer` (and its
    /// `ContextMenuTriggerRenderer`/`HoverCardTriggerRenderer` siblings,
    /// same copy-pasted shape) never checked `ctx.focused_node` at all
    /// before this — a keyboard user Tab-ing to the trigger (now
    /// possible on the canvas pane too, per this round's own
    /// `focus_order` fix; already true on native via `custom_
    /// is_focus_targetable`) would land on a visually invisible stop.
    /// Same acceptance shape as [`focused_node_paints_the_buttons_focus_
    /// ring`] above, just for a `Custom` leaf instead of a `NodeKind::
    /// Button`.
    #[test]
    fn focused_node_paints_the_alert_dialog_triggers_focus_ring() {
        fn quad_count(out: &WalkOutput) -> usize {
            out.scene
                .primitives
                .iter()
                .filter(|p| matches!(p, Primitive::Quad(_)))
                .count()
        }

        let core =
            CoreMikui::new().child(mikui_core::components::AlertDialog::new("Delete account"));
        let plain = walk(&core);
        let trigger_id = core
            .tree()
            .nodes()
            .find(|n| {
                matches!(&n.kind, NodeKind::Custom { type_name, .. } if type_name == "alert_dialog_trigger")
            })
            .expect("fixture must contain the alert_dialog_trigger node")
            .id;
        let trigger_rect = plain
            .hit_tests
            .iter()
            .find(|h| h.node == trigger_id)
            .expect("trigger must be hit-testable")
            .rect;

        let registry = WgpuRendererRegistry::with_defaults();
        let text_system = BitmapTextSystem::new();
        let options = WalkOptions {
            viewport: Size::new(800.0, 600.0),
            theme: WgpuTheme::default(),
            text_system: &text_system,
            slug_font_id: None,
            slug_font_id_bold: None,
            slug_font_id_medium: None,
            caret_visible: true,
            focus_ring_fade_delta: 1.0,
            scroll_offsets: &HashMap::new(),
            hovered_node: None,
            armed_node: None,
            focused_node: Some(trigger_id),
            root_backdrop: None,
            blend_space: BlendSpace::Linear,
        };
        let focused = walk_app_tree(core.tree(), &registry, &options).expect("walk");

        assert_eq!(
            quad_count(&focused),
            quad_count(&plain) + 1,
            "a focused alert_dialog_trigger must emit exactly one extra \
             Quad for the ring"
        );
        let ring = focused
            .scene
            .primitives
            .iter()
            .find_map(|p| match p {
                Primitive::Quad(q) if q.rect != trigger_rect => Some(q),
                _ => None,
            })
            .expect("focused trigger must emit a ring Quad outside its own rect");
        assert_eq!(ring.fill, Color::TRANSPARENT, "the ring must not fill");
        assert!(ring.stroke.is_some(), "the ring must stroke");
    }

    #[test]
    fn nova_badge_reserves_spinner_space_and_keeps_only_the_link_interactive() {
        use mikui_core::components::{Badge, BadgePalette, ButtonIconPosition, View};
        let core = CoreMikui::new().child(
            View::new()
                .class("flex items-center")
                .child(Badge::new("One").nova())
                .child(
                    Badge::new("One")
                        .palette(BadgePalette::BLUE)
                        .spinner(ButtonIconPosition::End)
                        .link("#one"),
                ),
        );
        let output = walk(&core);
        let [plain, link] = output
            .layouts
            .iter()
            .filter(|layout| {
                matches!(
                    core.tree().get(layout.node).map(|node| &node.kind),
                    Some(NodeKind::Custom { type_name, .. }) if type_name == "badge"
                )
            })
            .map(|layout| layout.rect)
            .collect::<Vec<_>>()
            .try_into()
            .expect("two laid-out badges");
        assert_eq!(plain.size.height, 20.0);
        assert_eq!(link.size.height, 20.0);
        assert_eq!(link.size.width - plain.size.width, 14.0);
        assert_eq!(output.hit_tests.len(), 1);
        assert_eq!(output.hit_tests[0].rect, link);
        assert!(output.scene.primitives.iter().any(|primitive| matches!(primitive, Primitive::Text(text) if text.content == "One" && text.style.weight == FontWeight::Medium)));
    }

    #[test]
    fn sized_alert_dialog_places_its_panel_and_inline_link_outside_normal_flow() {
        use mikui_core::components::{alert_dialog, AlertDialog, AlertDialogSize, Button};

        let mut core = CoreMikui::new()
            .child(
                AlertDialog::new("Delete chat")
                    .size(AlertDialogSize::Sm)
                    .title("Delete chat?")
                    .description_link("View ", "Settings", "#", " to manage chat history."),
            )
            .child(Button::new("Following").on_press(|| {}));
        let closed = walk(&core);
        let trigger = core.tree().nodes().find_map(|node| {
            matches!(&node.kind, NodeKind::Custom { type_name, .. } if type_name == "alert_dialog_trigger").then_some(node.id)
        }).unwrap();
        let following = core
            .tree()
            .nodes()
            .find_map(|node| {
                matches!(&node.kind, NodeKind::Button(props) if props.label == "Following")
                    .then_some(node.id)
            })
            .unwrap();
        let following_bounds = closed
            .layouts
            .iter()
            .find(|layout| layout.node == following)
            .unwrap()
            .rect;
        let natural_height = natural_content_height(core.tree(), &closed.layouts);
        assert!(alert_dialog::open_alert_dialog(core.tree_mut(), trigger));
        let open = walk(&core);
        let open_bounds = open
            .layouts
            .iter()
            .find(|layout| layout.node == following)
            .unwrap()
            .rect;
        assert_eq!(open_bounds, following_bounds);
        assert_eq!(
            natural_content_height(core.tree(), &open.layouts),
            natural_height
        );
        assert!(open
            .hit_tests
            .iter()
            .all(|hit| alert_dialog::trigger_for(core.tree(), hit.node) == Some(trigger)));
        let link = alert_dialog::description_link_id(core.tree(), trigger).unwrap();
        let cancel = alert_dialog::cancel_button_id(core.tree(), trigger).unwrap();
        let action = alert_dialog::action_button_id(core.tree(), trigger).unwrap();
        let rect = |id| {
            open.hit_tests
                .iter()
                .find(|hit| hit.node == id)
                .unwrap()
                .rect
        };
        let (link, cancel, action) = (rect(link), rect(cancel), rect(action));
        assert_eq!(cancel.size.width, action.size.width);
        assert_eq!(cancel.origin.y, action.origin.y);
        assert!(link.origin.y < cancel.origin.y);
        assert!(link.size.width < cancel.size.width);
    }

    #[test]
    fn accordion_layout_wraps_labels_and_mirrors_its_chevron_reservation() {
        use mikui_core::components::{Accordion, AccordionItem, Text, View};

        let mut core = CoreMikui::new().child(
            View::new().direction(mikui_runtime::Direction::Rtl).child(
                Accordion::new()
                    .bordered(true)
                    .item(
                        AccordionItem::new(
                            "A deliberately long question that has to wrap on a narrow screen",
                        )
                        .default_open(true)
                        .child(Text::new("Panel text").class("w-full text-sm")),
                    )
                    .item(AccordionItem::new("Disabled").disabled(true))
                    .item(AccordionItem::new("Last")),
            ),
        );
        let registry = WgpuRendererRegistry::with_defaults();
        let text_system = BitmapTextSystem::new();
        let options = WalkOptions {
            viewport: Size::new(220.0, 600.0),
            theme: WgpuTheme::default(),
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
        let painted = walk_app_tree(core.tree(), &registry, &options).unwrap();
        let [first, middle, last] = painted.hit_tests.as_slice() else {
            panic!("expected three triggers")
        };
        assert_eq!(first.rect.size.width, 218.0);
        assert_eq!(first.rect.size.width, last.rect.size.width);
        assert!(first.rect.size.height > last.rect.size.height);
        assert!(middle.disabled);
        let first_label = painted
            .scene
            .primitives
            .iter()
            .find_map(|primitive| match primitive {
                Primitive::Text(text) if text.content.starts_with("A deliberately") => Some(text),
                _ => None,
            })
            .unwrap();
        assert_eq!(first_label.style.align, TextAlign::End);
        assert_eq!(first_label.rect.origin.x - first.rect.origin.x, 33.0);
        assert_eq!(
            first.rect.origin.x + first.rect.size.width
                - first_label.rect.origin.x
                - first_label.rect.size.width,
            17.0
        );
        let panel = painted
            .scene
            .primitives
            .iter()
            .find_map(|primitive| match primitive {
                Primitive::Text(text) if text.content == "Panel text" => Some(text),
                _ => None,
            })
            .unwrap();
        assert!(panel.rect.origin.y + panel.rect.size.height <= middle.rect.origin.y - 11.0);
        assert!(mikui_core::components::disclosure::toggle_disclosure(
            core.tree_mut(),
            middle.node
        )
        .is_none());
        assert!(
            mikui_core::components::disclosure::toggle_disclosure(core.tree_mut(), last.node)
                .is_some()
        );
        let closed = walk_app_tree(core.tree(), &registry, &options).unwrap();
        assert!(closed.hit_tests[1].rect.origin.y < middle.rect.origin.y);
        assert!(!closed.scene.primitives.iter().any(
            |primitive| matches!(primitive, Primitive::Text(text) if text.content == "Panel text")
        ));
    }

    /// #582 round 4: `DisclosureTriggerRenderer` (`Collapsible`/
    /// `AccordionItem`'s shared trigger) is Tab-reachable on both native
    /// and canvas from this round on — same acceptance shape as
    /// [`focused_node_paints_the_alert_dialog_triggers_focus_ring`] above.
    #[test]
    fn focused_node_paints_the_disclosure_triggers_focus_ring() {
        fn quad_count(out: &WalkOutput) -> usize {
            out.scene
                .primitives
                .iter()
                .filter(|p| matches!(p, Primitive::Quad(_)))
                .count()
        }

        let core = CoreMikui::new().child(mikui_core::components::Collapsible::new("Section"));
        let plain = walk(&core);
        let trigger_id = core
            .tree()
            .nodes()
            .find(|n| {
                matches!(&n.kind, NodeKind::Custom { type_name, .. } if type_name == "disclosure_trigger")
            })
            .expect("fixture must contain the disclosure_trigger node")
            .id;
        let trigger_rect = plain
            .hit_tests
            .iter()
            .find(|h| h.node == trigger_id)
            .expect("trigger must be hit-testable")
            .rect;

        let registry = WgpuRendererRegistry::with_defaults();
        let text_system = BitmapTextSystem::new();
        let options = WalkOptions {
            viewport: Size::new(800.0, 600.0),
            theme: WgpuTheme::default(),
            text_system: &text_system,
            slug_font_id: None,
            slug_font_id_bold: None,
            slug_font_id_medium: None,
            caret_visible: true,
            focus_ring_fade_delta: 1.0,
            scroll_offsets: &HashMap::new(),
            hovered_node: None,
            armed_node: None,
            focused_node: Some(trigger_id),
            root_backdrop: None,
            blend_space: BlendSpace::Linear,
        };
        let focused = walk_app_tree(core.tree(), &registry, &options).expect("walk");

        assert_eq!(
            quad_count(&focused),
            quad_count(&plain) + 1,
            "a focused disclosure_trigger must emit exactly one extra \
             Quad for the ring"
        );
        let ring = focused
            .scene
            .primitives
            .iter()
            .find_map(|p| match p {
                Primitive::Quad(q) if q.rect != trigger_rect => Some(q),
                _ => None,
            })
            .expect("focused trigger must emit a ring Quad outside its own rect");
        assert_eq!(ring.fill, Color::TRANSPARENT, "the ring must not fill");
        assert!(ring.stroke.is_some(), "the ring must stroke");
    }

    /// A disabled button must never show a focus ring even if
    /// `ctx.focused_node` names it — `WgpuApp::focus_order` never puts a
    /// disabled node in the Tab order to begin with, but `render_button`
    /// guards it independently too (mirrors `disabled_button_ignores_armed_node`
    /// immediately above).
    #[test]
    fn disabled_button_ignores_focused_node() {
        let core = CoreMikui::new().child(
            Button::new("Save")
                .variant(ButtonVariant::Primary)
                .disabled(true)
                .on_press(|| {}),
        );
        let plain = walk(&core);
        let button_id = plain.hit_tests[0].node;
        let plain_quads = plain
            .scene
            .primitives
            .iter()
            .filter(|p| matches!(p, Primitive::Quad(_)))
            .count();

        let registry = WgpuRendererRegistry::with_defaults();
        let text_system = BitmapTextSystem::new();
        let options = WalkOptions {
            viewport: Size::new(800.0, 600.0),
            theme: WgpuTheme::default(),
            text_system: &text_system,
            slug_font_id: None,
            slug_font_id_bold: None,
            slug_font_id_medium: None,
            caret_visible: true,
            focus_ring_fade_delta: 1.0,
            scroll_offsets: &HashMap::new(),
            hovered_node: None,
            armed_node: None,
            focused_node: Some(button_id),
            root_backdrop: None,
            blend_space: BlendSpace::Linear,
        };
        let out = walk_app_tree(core.tree(), &registry, &options).expect("walk");
        let focused_quads = out
            .scene
            .primitives
            .iter()
            .filter(|p| matches!(p, Primitive::Quad(_)))
            .count();
        assert_eq!(
            focused_quads, plain_quads,
            "a disabled button's chrome must not gain a ring even if `ctx.focused_node` names it"
        );
    }

    /// #390: a Tab-focused, non-empty `ScrollArea` must paint exactly one
    /// extra `Quad` for its own focus ring — `emit_inset_focus_ring`, the
    /// *inset* counterpart to the `emit_focus_ring` mechanism
    /// [`focused_node_paints_the_buttons_focus_ring`] exercises for
    /// `Button` (#390 review round 2: an outset ring would get scissored
    /// away once a `ScrollArea` fills its parent's clip region — see
    /// `render_scroll_area`'s own doc comment), driven by `ctx.focused_node`
    /// naming the `ScrollArea`'s own `NodeId`.
    #[test]
    fn focused_node_paints_the_scroll_areas_focus_ring() {
        fn quad_count(out: &WalkOutput) -> usize {
            out.scene
                .primitives
                .iter()
                .filter(|p| matches!(p, Primitive::Quad(_)))
                .count()
        }

        let core = CoreMikui::new().child(
            ScrollArea::new().class("h-16").child(
                View::new()
                    .child(CoreText::new("line one"))
                    .child(CoreText::new("line two"))
                    .child(CoreText::new("line three"))
                    .child(CoreText::new("line four"))
                    .child(CoreText::new("line five")),
            ),
        );
        let scroll_id = core.tree().get(core.tree().root()).unwrap().children[0];
        let plain = walk(&core);
        let scroll_rect = plain
            .layouts
            .iter()
            .find(|l| l.node == scroll_id)
            .expect("ScrollArea must have its own layout entry")
            .rect;

        let registry = WgpuRendererRegistry::with_defaults();
        let text_system = BitmapTextSystem::new();
        let options = WalkOptions {
            viewport: Size::new(800.0, 600.0),
            theme: WgpuTheme::default(),
            text_system: &text_system,
            slug_font_id: None,
            slug_font_id_bold: None,
            slug_font_id_medium: None,
            caret_visible: true,
            focus_ring_fade_delta: 1.0,
            scroll_offsets: &HashMap::new(),
            hovered_node: None,
            armed_node: None,
            focused_node: Some(scroll_id),
            root_backdrop: None,
            blend_space: BlendSpace::Linear,
        };
        let focused = walk_app_tree(core.tree(), &registry, &options).expect("walk");

        assert_eq!(
            quad_count(&focused),
            quad_count(&plain) + 1,
            "a focused ScrollArea must emit exactly one extra Quad for the ring, \
             on top of whatever scrollbar chrome it already paints"
        );
        let ring = focused
            .scene
            .primitives
            .iter()
            .find_map(|p| match p {
                // #426: the scrollbar track now also paints a
                // transparent-fill Quad (by design — see `WgpuTheme::scrollbar`),
                // so `fill == Color::TRANSPARENT` alone no longer singles out
                // the ring; `stroke.is_some()` does (the track has none).
                Primitive::Quad(q)
                    if q.rect != scroll_rect
                        && q.fill == Color::TRANSPARENT
                        && q.stroke.is_some() =>
                {
                    Some(q)
                }
                _ => None,
            })
            .expect("focused ScrollArea must emit a transparent-fill, stroked ring Quad");
        assert!(
            ring.rect.origin.x > scroll_rect.origin.x
                && ring.rect.origin.y > scroll_rect.origin.y
                && ring.rect.width_end() < scroll_rect.width_end()
                && ring.rect.height_end() < scroll_rect.height_end(),
            "the ring must be inset from the ScrollArea's own box (#390 review \
             round 2), never outset past it: ring {:?} vs box {:?}",
            ring.rect,
            scroll_rect
        );
        assert!(ring.stroke.is_some(), "the ring must stroke");
        // #513 review round 5: the ring used to always pass a bare `0.0`
        // corner radius, predating the #505 rounded container — drawing
        // a square-cornered ring that overlapped the container's own
        // rounded corners. `emit_inset_focus_ring` shrinks whatever
        // radius it's handed by its own gap, so a nonzero result here
        // confirms the container's real radius is reaching it, not just
        // that *some* ring exists.
        assert!(
            ring.corner_radii.top_left > 0.0,
            "the ring must follow the container's own rounded corners, \
             not draw square ones: {:?}",
            ring.corner_radii
        );

        // #390 review round 2's other named scenario (besides nesting,
        // covered separately below): a ScrollArea flush against the
        // *window* edge, with no ancestor clip at all to blame — the box
        // here reaches the viewport's own right edge (no horizontal class
        // constrains its width), so an outset ring would have landed
        // partly outside the 800x600 viewport entirely.
        let viewport = Rect::new(Point::new(0.0, 0.0), options.viewport);
        assert_eq!(
            scroll_rect.width_end(),
            viewport.width_end(),
            "precondition: the ScrollArea must reach the viewport's own \
             right edge, with no margin to outset a ring into"
        );
        let overlap = viewport.intersect(ring.rect);
        assert!(
            (overlap.size.width - ring.rect.size.width).abs() < 0.5
                && (overlap.size.height - ring.rect.size.height).abs() < 0.5,
            "the ring must stay entirely within the viewport even when the \
             ScrollArea itself fills it edge to edge: ring {:?}, viewport {:?}",
            ring.rect,
            viewport
        );
    }

    /// #517: `#390` (above) only ever asserted the ring's *geometry* (inset,
    /// stroked, never past the box/viewport) — never its color's alpha. The
    /// `emit_inset_focus_ring` call site predates `#480`'s
    /// `FOCUS_RING_HALO_ALPHA` halo convention `render_button`'s
    /// `emit_focus_ring` call and `render_text_field`'s own
    /// `text_field_focus_ring_only_renders_when_focused` both already pin,
    /// and was never retrofitted to it, so this ring rendered at
    /// `focus_ring_color`'s raw (opaque) alpha instead of shadcn's
    /// `focus-visible:ring-ring/50` 50%-alpha halo.
    #[test]
    fn focused_scroll_areas_ring_color_is_scaled_by_the_shadcn_ring_slash_50_halo_alpha() {
        let core = CoreMikui::new().child(
            ScrollArea::new()
                .class("h-16")
                .child(View::new().child(CoreText::new("line one"))),
        );
        let scroll_id = core.tree().get(core.tree().root()).unwrap().children[0];

        let registry = WgpuRendererRegistry::with_defaults();
        let text_system = BitmapTextSystem::new();
        let theme = WgpuTheme::default();
        let options = WalkOptions {
            viewport: Size::new(800.0, 600.0),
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
            focused_node: Some(scroll_id),
            root_backdrop: None,
            blend_space: BlendSpace::Linear,
        };
        let focused = walk_app_tree(core.tree(), &registry, &options).expect("walk");
        let scroll_rect = focused
            .layouts
            .iter()
            .find(|l| l.node == scroll_id)
            .expect("ScrollArea must have its own layout entry")
            .rect;

        let ring = focused
            .scene
            .primitives
            .iter()
            .find_map(|p| match p {
                Primitive::Quad(q)
                    if q.rect != scroll_rect
                        && q.fill == Color::TRANSPARENT
                        && q.stroke.is_some() =>
                {
                    q.stroke
                }
                _ => None,
            })
            .expect("focused ScrollArea must emit a stroked ring Quad");
        // CSS mixes `ring/50` in sRGB with what is under the line, the
        // container's fill over the page.
        let under = crate::theme::srgb_over(
            theme.scroll_area_container().fill,
            seed_ambient_background(&theme, None),
        );
        assert_eq!(
            ring.color,
            crate::components::halo_color(
                theme
                    .tokens
                    .primary_ring
                    .multiply_alpha(FOCUS_RING_HALO_ALPHA),
                under,
                BlendSpace::Linear,
            ),
            "the list's focus ring must tint --ring at the same ring/50 halo \
             alpha Button/TextField already use, not the token's raw alpha"
        );
    }

    /// #390 review round 2: the reviewer's own repro for why the ring must
    /// be inset, not outset — a `ScrollArea` nested inside another, filling
    /// the outer's box exactly with no margin to outset into. By the time
    /// the inner `ScrollArea`'s own ring paints, its own `push_clip`/
    /// `pop_clip` pair has already closed, so the only clip scope left
    /// active is the outer `ScrollArea`'s, still open (`render_scroll_area`
    /// only pops its own clip *before* painting its ring, not before
    /// returning to its parent's `walk_children` call). An outset ring here
    /// would land entirely outside that still-active clip and get
    /// scissored away — this replays the primitive stream's `PushClip`/
    /// `PopClip` pairs (the same intersect-narrowing contract
    /// `render_scroll_area`'s own `push_clip` call documents) to confirm
    /// the real clip scope at the point the ring is painted, not just that
    /// a ring primitive exists somewhere in the scene.
    #[test]
    fn focused_nested_scroll_areas_ring_stays_within_the_ancestors_clip_scissor() {
        let core = CoreMikui::new().child(
            ScrollArea::new().class("h-32").child(
                ScrollArea::new()
                    .class("h-32")
                    .child(CoreText::new("line one"))
                    .child(CoreText::new("line two"))
                    .child(CoreText::new("line three"))
                    .child(CoreText::new("line four"))
                    .child(CoreText::new("line five"))
                    .child(CoreText::new("line six")),
            ),
        );
        let outer_id = core.tree().get(core.tree().root()).unwrap().children[0];
        let inner_id = core.tree().get(outer_id).unwrap().children[0];

        let plain = walk(&core);
        let outer_rect = plain
            .layouts
            .iter()
            .find(|l| l.node == outer_id)
            .expect("outer layout")
            .rect;
        let inner_rect = plain
            .layouts
            .iter()
            .find(|l| l.node == inner_id)
            .expect("inner layout")
            .rect;
        // #513 review round 8: the inner `ScrollArea` is itself content of
        // the outer one, so it's now inset from the outer's own border
        // width on every side (`LeafMeasure::scroll_area_inset`, #513
        // review round 9 — `mikui-layout` now folds the border into the
        // outer's own padding, so this is no longer a post-hoc shift, but
        // the inner box ends up in the exact same place either way) — it
        // no longer fills the outer's box in *exact* `Rect` equality, but
        // still has no meaningful margin (one hairline) beyond that
        // uniform inset to outset a ring into, which is the scenario this
        // test actually exercises.
        let theme = WgpuTheme::default();
        let border_width = theme.tokens.spacing.stroke_width_hairline;
        assert_eq!(
            inner_rect,
            outer_rect.inset(Insets::all(border_width)),
            "precondition: the inner ScrollArea must sit flush with the \
             outer's own border-inset box on all four sides, with no \
             further margin around it to outset a ring into — otherwise \
             this isn't actually exercising the clipping gap"
        );

        let registry = WgpuRendererRegistry::with_defaults();
        let text_system = BitmapTextSystem::new();
        let options = WalkOptions {
            viewport: Size::new(800.0, 600.0),
            theme: WgpuTheme::default(),
            text_system: &text_system,
            slug_font_id: None,
            slug_font_id_bold: None,
            slug_font_id_medium: None,
            caret_visible: true,
            focus_ring_fade_delta: 1.0,
            scroll_offsets: &HashMap::new(),
            hovered_node: None,
            armed_node: None,
            focused_node: Some(inner_id),
            root_backdrop: None,
            blend_space: BlendSpace::Linear,
        };
        let out = walk_app_tree(core.tree(), &registry, &options).expect("walk");

        let mut clip_stack: Vec<Rect> = Vec::new();
        let mut ring = None;
        let mut active_clip_at_ring = None;
        for primitive in &out.scene.primitives {
            match primitive {
                // #511: a `ScrollArea`'s own clip is now `PushClipRounded`,
                // not `PushClip` — same rectangular narrowing either way
                // (this test only tracks the plain rect, not the mask).
                Primitive::PushClip(rect) | Primitive::PushClipRounded(rect, _) => {
                    let narrowed = clip_stack.last().map_or(*rect, |c| c.intersect(*rect));
                    clip_stack.push(narrowed);
                }
                Primitive::PopClip => {
                    clip_stack.pop();
                }
                // #426: the scrollbar track also paints a transparent-fill
                // Quad now (by design), so `stroke.is_some()` (the track
                // has none) is needed to single out the ring here too.
                Primitive::Quad(q)
                    if q.rect != inner_rect
                        && q.fill == Color::TRANSPARENT
                        && q.stroke.is_some() =>
                {
                    ring = Some(*q);
                    active_clip_at_ring = clip_stack.last().copied();
                }
                _ => {}
            }
        }
        let ring = ring.expect("the focused inner ScrollArea must emit a ring Quad");

        assert!(
            ring.rect.origin.x > inner_rect.origin.x
                && ring.rect.origin.y > inner_rect.origin.y
                && ring.rect.width_end() < inner_rect.width_end()
                && ring.rect.height_end() < inner_rect.height_end(),
            "the ring must be inset inside the inner ScrollArea's own box: \
             ring {:?} vs box {:?}",
            ring.rect,
            inner_rect
        );

        let active_clip = active_clip_at_ring.expect(
            "the outer ScrollArea's own push_clip scope must still be open \
             when the inner ScrollArea's ring is painted",
        );
        let overlap = active_clip.intersect(ring.rect);
        assert!(
            (overlap.size.width - ring.rect.size.width).abs() < 0.5
                && (overlap.size.height - ring.rect.size.height).abs() < 0.5,
            "the ring must stay entirely within whatever clip scope is \
             active when it's painted, not get scissored away by it — this \
             is exactly what a plain primitive-count assertion misses: \
             ring {:?}, active clip {:?}",
            ring.rect,
            active_clip
        );
    }

    /// #390: an empty `ScrollArea` (no children at all) is never a Tab
    /// stop (`WgpuApp::focus_order` skips it), but `render_scroll_area`
    /// guards its own paint independently too, same convention
    /// `disabled_button_ignores_focused_node` establishes for `Button` —
    /// a stray `ctx.focused_node` naming it (e.g. a stale focus target
    /// surviving a tree edit that removed its last child) must never
    /// paint a ring around nothing.
    #[test]
    fn empty_scroll_area_ignores_focused_node() {
        let core = CoreMikui::new().child(ScrollArea::new().class("h-16"));
        let scroll_id = core.tree().get(core.tree().root()).unwrap().children[0];

        let registry = WgpuRendererRegistry::with_defaults();
        let text_system = BitmapTextSystem::new();
        let options = WalkOptions {
            viewport: Size::new(800.0, 600.0),
            theme: WgpuTheme::default(),
            text_system: &text_system,
            slug_font_id: None,
            slug_font_id_bold: None,
            slug_font_id_medium: None,
            caret_visible: true,
            focus_ring_fade_delta: 1.0,
            scroll_offsets: &HashMap::new(),
            hovered_node: None,
            armed_node: None,
            focused_node: Some(scroll_id),
            root_backdrop: None,
            blend_space: BlendSpace::Linear,
        };
        let out = walk_app_tree(core.tree(), &registry, &options).expect("walk");
        let quads = out
            .scene
            .primitives
            .iter()
            .filter(|p| matches!(p, Primitive::Quad(_)))
            .count();
        // #505: an empty `ScrollArea` still paints its own static border/
        // background container chrome (unconditional, like `render_card`'s
        // own background — see `render_scroll_area`'s doc comment) even
        // though it never paints scrollbar chrome or (this test's real
        // assertion) a focus ring. Off `slug`, that container chrome is a
        // `Quad`; under the default `slug` feature it's a `VectorPath`
        // pair instead, so only the non-`slug` lane's expected count grows.
        #[cfg(feature = "slug")]
        let expected_quads = 0;
        #[cfg(not(feature = "slug"))]
        let expected_quads = 1;
        assert_eq!(
            quads, expected_quads,
            "an empty ScrollArea paints no scrollbar chrome and, even with \
             `ctx.focused_node` naming it, no focus ring either (only its \
             own #505 container chrome, off `slug`)"
        );
    }

    /// #359: a button with an `active:` override must not paint it merely
    /// from being hovered — the override only applies while actually
    /// armed (pressed), mirroring `hover:`'s own exact-condition guard.
    #[test]
    fn active_state_variant_does_not_apply_while_merely_hovered() {
        let find_fill = |out: &WalkOutput| {
            out.scene
                .primitives
                .iter()
                .find_map(|p| match p {
                    Primitive::Quad(q) => Some(q.fill),
                    _ => None,
                })
                .expect("button must paint a quad")
        };

        let core = CoreMikui::new().child(
            Button::new("Save")
                .variant(ButtonVariant::Primary)
                .class("active:bg-card active:text-foreground")
                .on_press(|| {}),
        );
        let base = walk(&core);
        let button_id = base.hit_tests[0].node;

        let registry = WgpuRendererRegistry::with_defaults();
        let text_system = BitmapTextSystem::new();
        let options = WalkOptions {
            viewport: Size::new(800.0, 600.0),
            theme: WgpuTheme::default(),
            text_system: &text_system,
            slug_font_id: None,
            slug_font_id_bold: None,
            slug_font_id_medium: None,
            caret_visible: true,
            focus_ring_fade_delta: 1.0,
            scroll_offsets: &HashMap::new(),
            hovered_node: Some(button_id),
            armed_node: None,
            focused_node: None,
            root_backdrop: None,
            blend_space: BlendSpace::Linear,
        };
        let out = walk_app_tree(core.tree(), &registry, &options).expect("walk hovered");
        let theme = WgpuTheme::default();
        let style = theme.button_style(ThemeButtonVariant::Default, ButtonSize::Default);
        assert_eq!(
            find_fill(&out),
            style.active_fill,
            "hovered-only must still paint the built-in active_fill, never the active: override"
        );
        assert_ne!(
            find_fill(&out),
            color_role_fill(ColorRole::Card, &theme),
            "an active: override must not apply while the button is only hovered, not armed"
        );
    }

    /// #359: a class-declared `active:` override wins outright (no
    /// dimming) while the button is armed (pressed), mirroring `hover:`'s
    /// own override precedence (#294).
    #[test]
    fn active_state_variant_overrides_fill_and_label_while_armed() {
        let find_fill = |out: &WalkOutput| {
            out.scene
                .primitives
                .iter()
                .find_map(|p| match p {
                    Primitive::Quad(q) => Some(q.fill),
                    _ => None,
                })
                .expect("button must paint a quad")
        };

        let core = CoreMikui::new().child(
            Button::new("Save")
                .variant(ButtonVariant::Primary)
                .class("active:bg-card active:text-foreground")
                .on_press(|| {}),
        );
        let base = walk(&core);
        let button_id = base.hit_tests[0].node;

        let registry = WgpuRendererRegistry::with_defaults();
        let text_system = BitmapTextSystem::new();
        let options = WalkOptions {
            viewport: Size::new(800.0, 600.0),
            theme: WgpuTheme::default(),
            text_system: &text_system,
            slug_font_id: None,
            slug_font_id_bold: None,
            slug_font_id_medium: None,
            caret_visible: true,
            focus_ring_fade_delta: 1.0,
            scroll_offsets: &HashMap::new(),
            hovered_node: Some(button_id),
            armed_node: Some(button_id),
            focused_node: None,
            root_backdrop: None,
            blend_space: BlendSpace::Linear,
        };
        let out = walk_app_tree(core.tree(), &registry, &options).expect("walk armed");
        let theme = WgpuTheme::default();
        assert_eq!(
            find_fill(&out),
            color_role_fill(ColorRole::Card, &theme),
            "the active: override's `bg-card` must apply while the button is armed"
        );
    }

    /// #359: `active:` must win over a class-declared `hover:` override on
    /// the same button while armed — a press always implies hover (#366),
    /// so without `active:` taking precedence ahead of the `hover:`
    /// branch, a button declaring both could never actually show its
    /// `active:` look. Matches Tailwind, where `active:` beats `hover:`
    /// when both match.
    #[test]
    fn active_state_variant_wins_over_hover_override_while_armed() {
        let find_fill = |out: &WalkOutput| {
            out.scene
                .primitives
                .iter()
                .find_map(|p| match p {
                    Primitive::Quad(q) => Some(q.fill),
                    _ => None,
                })
                .expect("button must paint a quad")
        };

        let core = CoreMikui::new().child(
            Button::new("Save")
                .variant(ButtonVariant::Primary)
                .class("hover:bg-accent active:bg-card")
                .on_press(|| {}),
        );
        let base = walk(&core);
        let button_id = base.hit_tests[0].node;

        let registry = WgpuRendererRegistry::with_defaults();
        let text_system = BitmapTextSystem::new();
        let options = WalkOptions {
            viewport: Size::new(800.0, 600.0),
            theme: WgpuTheme::default(),
            text_system: &text_system,
            slug_font_id: None,
            slug_font_id_bold: None,
            slug_font_id_medium: None,
            caret_visible: true,
            focus_ring_fade_delta: 1.0,
            scroll_offsets: &HashMap::new(),
            hovered_node: Some(button_id),
            armed_node: Some(button_id),
            focused_node: None,
            root_backdrop: None,
            blend_space: BlendSpace::Linear,
        };
        let out = walk_app_tree(core.tree(), &registry, &options).expect("walk armed+hovered");
        let theme = WgpuTheme::default();
        assert_eq!(
            find_fill(&out),
            color_role_fill(ColorRole::Card, &theme),
            "active:'s bg-card must win over hover:'s bg-accent while armed"
        );
        assert_ne!(
            find_fill(&out),
            color_role_fill(ColorRole::Accent, &theme),
            "hover:'s override must not win once active: also applies"
        );
    }

    /// #359 review: `active:`/`hover:` resolve per color channel, not as
    /// two competing all-or-nothing blocks. `active:text-foreground`
    /// declares only the foreground channel — the unrelated
    /// `hover:bg-accent` background must still apply while armed (a press
    /// always implies hover), not fall back to the generic `active_fill`
    /// just because *some* `active:` override exists on the button.
    #[test]
    fn active_state_variant_on_one_channel_preserves_hover_override_on_the_other() {
        let find_quad = |out: &WalkOutput| {
            out.scene
                .primitives
                .iter()
                .find_map(|p| match p {
                    Primitive::Quad(q) => Some(*q),
                    _ => None,
                })
                .expect("button must paint a quad")
        };

        let core = CoreMikui::new().child(
            Button::new("Save")
                .variant(ButtonVariant::Primary)
                .class("hover:bg-accent active:text-foreground")
                .on_press(|| {}),
        );
        let base = walk(&core);
        let button_id = base.hit_tests[0].node;

        let registry = WgpuRendererRegistry::with_defaults();
        let text_system = BitmapTextSystem::new();
        let options = WalkOptions {
            viewport: Size::new(800.0, 600.0),
            theme: WgpuTheme::default(),
            text_system: &text_system,
            slug_font_id: None,
            slug_font_id_bold: None,
            slug_font_id_medium: None,
            caret_visible: true,
            focus_ring_fade_delta: 1.0,
            scroll_offsets: &HashMap::new(),
            hovered_node: Some(button_id),
            armed_node: Some(button_id),
            focused_node: None,
            root_backdrop: None,
            blend_space: BlendSpace::Linear,
        };
        let out = walk_app_tree(core.tree(), &registry, &options).expect("walk armed+hovered");
        let theme = WgpuTheme::default();
        let quad = find_quad(&out);
        assert_eq!(
            quad.fill,
            color_role_fill(ColorRole::Accent, &theme),
            "hover:bg-accent's background must survive even though active: only \
             declares the foreground channel"
        );
        let style = theme.button_style(ThemeButtonVariant::Default, ButtonSize::Default);
        assert_ne!(
            quad.fill, style.active_fill,
            "the background must not silently fall back to active_fill just because \
             an active: override exists for a different channel"
        );
    }

    /// #359 review, the mirror image of
    /// `active_state_variant_on_one_channel_preserves_hover_override_on_the_other`:
    /// `active:bg-card` declares only the background channel — the
    /// unrelated `hover:text-muted-foreground` foreground must still apply
    /// while armed, not fall back to the generic `active_label`.
    #[test]
    fn active_state_variant_on_background_preserves_hover_override_on_foreground() {
        let core = CoreMikui::new().child(
            Button::new("Save")
                .variant(ButtonVariant::Primary)
                .class("hover:text-muted-foreground active:bg-card")
                .on_press(|| {}),
        );
        let base = walk(&core);
        let button_id = base.hit_tests[0].node;

        let registry = WgpuRendererRegistry::with_defaults();
        let text_system = BitmapTextSystem::new();
        let options = WalkOptions {
            viewport: Size::new(800.0, 600.0),
            theme: WgpuTheme::default(),
            text_system: &text_system,
            slug_font_id: None,
            slug_font_id_bold: None,
            slug_font_id_medium: None,
            caret_visible: true,
            focus_ring_fade_delta: 1.0,
            scroll_offsets: &HashMap::new(),
            hovered_node: Some(button_id),
            armed_node: Some(button_id),
            focused_node: None,
            root_backdrop: None,
            blend_space: BlendSpace::Linear,
        };
        let out = walk_app_tree(core.tree(), &registry, &options).expect("walk armed+hovered");
        let theme = WgpuTheme::default();
        let label_color = text_primitives(&out.scene)
            .first()
            .expect("button must paint a label")
            .style
            .color;
        assert_eq!(
            label_color,
            color_role_foreground(ColorRole::MutedForeground, &theme),
            "hover:text-muted-foreground's label color must survive even though \
             active: only declares the background channel"
        );
        let style = theme.button_style(ThemeButtonVariant::Default, ButtonSize::Default);
        assert_ne!(
            label_color, style.active_label,
            "the label must not silently fall back to active_label just because an \
             active: override exists for a different channel"
        );
    }

    /// #294 acceptance criterion: `disabled:` is the state variant that
    /// gets a real backend consumer on `mikui-graphics` too (mirroring
    /// `mikui-console`'s #269 `hover:` treatment) — its color role wins
    /// over the plain idle role, but [`disabled_dim`] (#506) still dims
    /// the result so #245's "visually distinct regardless of variant"
    /// invariant holds either way.
    #[test]
    fn disabled_state_variant_overrides_role_color_but_still_dims() {
        let theme = WgpuTheme::default();
        let core = CoreMikui::new().child(
            Button::new("Save")
                .variant(ButtonVariant::Primary)
                .class("disabled:bg-card disabled:text-foreground")
                .disabled(true)
                .on_press(|| {}),
        );
        let out = walk(&core);
        let fill = out
            .scene
            .primitives
            .iter()
            .find_map(|p| match p {
                Primitive::Quad(q) => Some(q.fill),
                _ => None,
            })
            .expect("disabled button must still paint a quad");

        // #506 review round 5: this button has no ancestor `Card`/`bg-*`
        // `View`, so the real ambient backdrop `render_button` dims
        // against is the page itself (`ctx.current_background`'s root
        // seed), not `style.disabled_backdrop`'s theme-level `card_fill`
        // guess.
        let page_backdrop = Color {
            a: 1.0,
            ..theme.tokens.surface
        };
        let expected = disabled_dim(
            color_role_fill(ColorRole::Card, &theme),
            page_backdrop,
            page_backdrop,
            BlendSpace::Linear,
        );
        assert_eq!(
            fill, expected,
            "disabled: override role must be dimmed by the same helper as the \
             plain disabled look"
        );

        let plain_disabled = CoreMikui::new().child(
            Button::new("Save")
                .variant(ButtonVariant::Primary)
                .disabled(true)
                .on_press(|| {}),
        );
        let plain_out = walk(&plain_disabled);
        let plain_fill = plain_out
            .scene
            .primitives
            .iter()
            .find_map(|p| match p {
                Primitive::Quad(q) => Some(q.fill),
                _ => None,
            })
            .unwrap();
        assert_ne!(
            fill, plain_fill,
            "the disabled: override must differ from the default disabled-dim look"
        );
    }

    /// A minimal light palette (#506 review round 5), mirroring just the
    /// handful of fields `examples/shadcn-parity::light_theme()` actually
    /// overrides that this matrix needs — `surface`/`card_fill` (both
    /// pure white post-#499) and `border` (black at shadcn's real
    /// `--border` alpha) — following `card_shadow_vector_gpu::
    /// light_surface_theme()`'s own precedent of overriding only the
    /// fields a test needs rather than depending on the example crate
    /// (which isn't a dev-dependency of this one). `button_default_idle_fill`/
    /// `button_default_idle_label` deliberately stay at `WgpuTheme::default()`'s
    /// own dark-palette values here too, matching `light_theme()` itself
    /// (#480/#366: `ButtonVariant::Default`'s idle look is its own token,
    /// not derived from `primary`, and `light_theme()` doesn't touch it).
    fn light_theme_for_test() -> WgpuTheme {
        let mut theme = WgpuTheme::default();
        theme.tokens.surface = Color::from_srgb(1.0, 1.0, 1.0);
        theme.tokens.card_fill = Color::from_srgb(1.0, 1.0, 1.0);
        theme.tokens.border = Color::from_srgb_a(0.0, 0.0, 0.0, 0.12);
        theme
    }

    /// #506 review round 5's full acceptance matrix: {Default, Outline,
    /// Secondary} variants × {dark (crate default), light} themes ×
    /// {page surface, inside a `Card`} backdrops. Each case's expected
    /// fill/stroke/label is derived independently, right here, from the
    /// literal theme tokens and the group-opacity formula — never by
    /// calling `disabled_dim`/`composite_over` under test — then compared
    /// against what `render_button` (the real walker path, not
    /// `components::button::button_with` directly) actually painted.
    ///
    /// This is what catches round 4's exact bug (the border resolved
    /// against the backdrop instead of the fill) and round 5's own fix
    /// (the backdrop itself coming from the live ambient render context,
    /// not a hardcoded `card_fill` assumption) at once, across every
    /// combination a real app can put a disabled `Button` in.
    #[test]
    fn disabled_dim_matches_group_opacity_across_variant_theme_and_backdrop_matrix() {
        // Round 8/10: `walk_with_theme` bakes in `BlendSpace::Linear` — this
        // renderer's own native GPU blend (ADR 0006) — so `composite`
        // (resolving a layer's real, enabled appearance, step 1) blends in
        // `Linear` too (see `BlendSpace`'s own doc for why round 7's
        // "always sRGB" claim was wrong for native). `lerp` (the final
        // group-opacity blend, step 2) always runs in direct sRGB instead,
        // regardless of the render pipeline — a document-level CSS
        // semantic, not an internal GPU blend (round 10, correcting round
        // 8's claim that *every* step follows the pipeline's own space).
        let composite = |fg: Color, bg: Color| -> Color {
            let blend = |fg_c: f32, bg_c: f32| -> f32 {
                let fg_l = crate::types::srgb_to_linear(fg_c);
                let bg_l = crate::types::srgb_to_linear(bg_c);
                crate::types::linear_to_srgb(fg_l * fg.a + bg_l * (1.0 - fg.a))
            };
            Color::from_srgb(blend(fg.r, bg.r), blend(fg.g, bg.g), blend(fg.b, bg.b))
        };
        let lerp = |backdrop: Color, visible: Color| -> Color {
            let k = 0.5_f32;
            let blend = |bg_c: f32, fg_c: f32| -> f32 { fg_c * k + bg_c * (1.0 - k) };
            Color::from_srgb(
                blend(backdrop.r, visible.r),
                blend(backdrop.g, visible.g),
                blend(backdrop.b, visible.b),
            )
        };
        // Mirrors `disabled_dim`'s own shape exactly, including its
        // fully-transparent-layer short-circuit (round 7: `Default`'s
        // `idle_stroke` is now `Color::TRANSPARENT` — without this, the
        // test would compute a real lerped color for a layer production
        // never paints).
        let group_target = |color: Color, painted_over: Color, backdrop: Color| -> Color {
            if color.a <= 0.0 {
                return color;
            }
            lerp(backdrop, composite(color, painted_over))
        };

        #[derive(Clone, Copy)]
        enum Backdrop {
            Page,
            Card,
        }

        let cases: &[(ThemeButtonVariant, ButtonVariant, &str)] = &[
            (
                ThemeButtonVariant::Default,
                ButtonVariant::Primary,
                "Default",
            ),
            (
                ThemeButtonVariant::Outline,
                ButtonVariant::Outline,
                "Outline",
            ),
            (
                ThemeButtonVariant::Secondary,
                ButtonVariant::Secondary,
                "Secondary",
            ),
        ];

        for (theme_variant, core_variant, label) in cases {
            for (theme_name, theme) in [
                ("dark", WgpuTheme::default()),
                ("light", light_theme_for_test()),
            ] {
                for backdrop_kind in [Backdrop::Page, Backdrop::Card] {
                    let page_backdrop = Color {
                        a: 1.0,
                        ..theme.tokens.surface
                    };
                    let backdrop = match backdrop_kind {
                        Backdrop::Page => page_backdrop,
                        Backdrop::Card => composite(theme.tokens.card_fill, page_backdrop),
                    };

                    let style = theme.button_style(*theme_variant, ButtonSize::Default);
                    let visible_fill = composite(style.idle_fill, backdrop);
                    let fill_target = group_target(style.idle_fill, backdrop, backdrop);
                    let stroke_target = group_target(style.idle_stroke, visible_fill, backdrop);
                    let label_target = group_target(style.idle_label, visible_fill, backdrop);

                    let button = Button::new("Save").variant(*core_variant).disabled(true);
                    let core = match backdrop_kind {
                        Backdrop::Page => CoreMikui::new().child(button),
                        Backdrop::Card => CoreMikui::new().child(Card::new().child(button)),
                    };
                    let out = walk_with_theme(&core, theme);

                    // The button is always the last node painted in each
                    // tree (a `Card`'s own background/shadow quads, when
                    // present, all come first) — unlike `first_fill`'s
                    // 2-primitive `button_with` fixtures, this walks a
                    // real tree where `Card`'s own chrome paints before
                    // its children.
                    let painted_fill = out
                        .scene
                        .primitives
                        .iter()
                        .filter_map(|p| match p {
                            Primitive::Quad(q) => Some(q),
                            _ => None,
                        })
                        .next_back()
                        .unwrap_or_else(|| panic!("{label}/{theme_name}: must paint a quad"));
                    let painted_label = text_primitives(&out.scene)
                        .first()
                        .unwrap_or_else(|| panic!("{label}/{theme_name}: must paint a label"))
                        .style
                        .color;

                    let backdrop_desc = match backdrop_kind {
                        Backdrop::Page => "page",
                        Backdrop::Card => "card",
                    };
                    assert!(
                        (painted_fill.fill.r - fill_target.r).abs() < 0.02,
                        "{label}/{theme_name}/{backdrop_desc}: fill {:?} != target {:?}",
                        painted_fill.fill,
                        fill_target
                    );
                    assert!(
                        (painted_label.r - label_target.r).abs() < 0.02,
                        "{label}/{theme_name}/{backdrop_desc}: label {:?} != target {:?}",
                        painted_label,
                        label_target
                    );
                    if let Some(stroke) = painted_fill.stroke.as_ref() {
                        assert!(
                            (stroke.color.r - stroke_target.r).abs() < 0.02,
                            "{label}/{theme_name}/{backdrop_desc}: stroke {:?} != target {:?} \
                             (must resolve against the fill it paints over, not the backdrop \
                             directly)",
                            stroke.color,
                            stroke_target
                        );
                    }
                }
            }
        }
    }

    /// #506 review round 6: a page-level disabled `Button` must dim
    /// against whatever `WalkOptions::root_backdrop` is actually given
    /// (`Some(_)`) rather than silently falling back to the walker's own
    /// `theme.tokens.surface` default (used when `root_backdrop` is
    /// `None`) — the real wiring behind `Some(_)` is `app.rs`'s
    /// `root_backdrop_for_window_state`, which as of #549 passes the
    /// active theme's own `surface` too (a real window's `Renderer` now
    /// clears to that same color, not the old fixed
    /// `render::native_clear_color` — see `Renderer::clear_color`'s own
    /// doc comment), so this test's two candidate backdrops are
    /// deliberately picked apart with an arbitrary, clearly-different
    /// `real_backdrop` literal rather than a real theme's `surface`, so a
    /// regression that silently ignores `Some(_)` in favor of the
    /// `None`-path fallback is still unmistakable. Uses
    /// `ButtonVariant::Outline`, whose idle fill is translucent enough
    /// (~0.007 alpha in the default dark theme) that the backdrop
    /// dominates the painted color almost entirely — the gap this test
    /// must catch would otherwise sit close to the assertion tolerance
    /// for an almost-opaque fill like `Default`'s.
    #[test]
    fn disabled_dim_uses_the_real_native_clear_color_as_root_backdrop() {
        // Round 8/10: this test's own `WalkOptions::blend_space` below is
        // `BlendSpace::Linear` (this crate's native GPU blend, ADR 0006),
        // so `composite` (step 1, resolving the real enabled appearance)
        // blends in `Linear` too. `lerp` (step 2, the final group-opacity
        // blend) always runs in direct sRGB instead, regardless of the
        // pipeline (round 10 — a document-level CSS semantic, not an
        // internal GPU blend).
        let composite = |fg: Color, bg: Color| -> Color {
            let blend = |fg_c: f32, bg_c: f32| -> f32 {
                let fg_l = crate::types::srgb_to_linear(fg_c);
                let bg_l = crate::types::srgb_to_linear(bg_c);
                crate::types::linear_to_srgb(fg_l * fg.a + bg_l * (1.0 - fg.a))
            };
            Color::from_srgb(blend(fg.r, bg.r), blend(fg.g, bg.g), blend(fg.b, bg.b))
        };
        let lerp = |backdrop: Color, visible: Color| -> Color {
            let k = 0.5_f32;
            let blend = |bg_c: f32, fg_c: f32| -> f32 { fg_c * k + bg_c * (1.0 - k) };
            Color::from_srgb(
                blend(backdrop.r, visible.r),
                blend(backdrop.g, visible.g),
                blend(backdrop.b, visible.b),
            )
        };

        let theme = WgpuTheme::dark();
        let real_backdrop = crate::render::native_clear_color();
        let fallback_backdrop = Color {
            a: 1.0,
            ..theme.tokens.surface
        };
        // Sanity: the two candidate backdrops must differ enough that a
        // wiring bug (silently falling back to `tokens.surface`, or vice
        // versa) is unmistakable against this test's tolerance.
        assert!(
            (real_backdrop.r - fallback_backdrop.r).abs() > 0.05,
            "sanity: native_clear_color must differ visibly from tokens.surface for this \
             test to distinguish them"
        );

        let style = theme.button_style(ThemeButtonVariant::Outline, ButtonSize::Default);
        assert!(
            style.idle_fill.a < 0.1,
            "sanity: Outline's idle fill must be near-transparent, so the backdrop (not \
             the fill color) dominates the painted result"
        );
        let real_target = lerp(real_backdrop, composite(style.idle_fill, real_backdrop));
        let fallback_target = lerp(
            fallback_backdrop,
            composite(style.idle_fill, fallback_backdrop),
        );
        assert!(
            (real_target.r - fallback_target.r).abs() > 0.02,
            "sanity: the two targets must differ enough for a 1/255 tolerance to tell them \
             apart — real={real_target:?} fallback={fallback_target:?}"
        );

        let registry = WgpuRendererRegistry::with_defaults();
        let text_system = BitmapTextSystem::new();
        let options = WalkOptions {
            viewport: Size::new(800.0, 600.0),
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
            root_backdrop: Some(real_backdrop),
            blend_space: BlendSpace::Linear,
        };
        let core = CoreMikui::new().child(
            Button::new("Cancel")
                .variant(ButtonVariant::Outline)
                .disabled(true),
        );
        let out = walk_app_tree(core.tree(), &registry, &options).expect("walk");

        let painted_fill = out
            .scene
            .primitives
            .iter()
            .find_map(|p| match p {
                Primitive::Quad(q) => Some(q.fill),
                _ => None,
            })
            .expect("disabled button must still paint a quad");

        let tolerance = 1.0 / 255.0;
        assert!(
            (painted_fill.r - real_target.r).abs() < tolerance,
            "fill {painted_fill:?} must match the group-opacity target against the real \
             native clear color ({real_target:?})"
        );
        assert!(
            (painted_fill.r - fallback_target.r).abs() > tolerance,
            "fill {painted_fill:?} must NOT match the `tokens.surface` fallback target \
             ({fallback_target:?}) — `root_backdrop: Some(_)` must actually be used, not \
             silently ignored"
        );
    }

    /// #558 vibrancy review round 6/7 regression: a vibrancy window's real
    /// `root_backdrop` is genuinely transparent (`a: 0.0`, the reviewer's
    /// own reproduction — `Renderer::clear_color_for_theme`'s result when
    /// vibrancy is armed), not the always-opaque literal every other test
    /// in this file (including the one directly above) exercises.
    ///
    /// Round 6 fixed `composite_over`'s forced `a: 1.0` output, but
    /// `disabled_dim`'s own final step still *replaced* the composited
    /// alpha with the flat `DISABLED_CSS_ALPHA_FACTOR` instead of scaling
    /// it — round 7's own finding, reproduced here: compositing over a
    /// `0.0`-alpha backdrop leaves `visible.a` exactly equal to the
    /// fill's own near-zero *enabled* coverage (nothing behind it to add
    /// opacity), so replacing that with a flat `0.5` made a disabled
    /// Outline button's fill alpha jump from near-invisible (enabled) to
    /// a conspicuous `0.5` — *more* opaque than enabled, not half as
    /// visible — painting a panel over the live blur. The correct CSS
    /// result scales the enabled coverage *down* by the group-opacity
    /// factor instead.
    #[test]
    fn disabled_dim_preserves_group_opacity_alpha_over_a_transparent_root_backdrop() {
        let theme = WgpuTheme::dark();
        let style = theme.button_style(ThemeButtonVariant::Outline, ButtonSize::Default);
        assert!(
            style.idle_fill.a < 0.1,
            "sanity: Outline's idle fill must be near-transparent enabled, so this test \
             actually exercises the near-zero-to-dimmed jump the reviewer reported, got {}",
            style.idle_fill.a
        );

        let registry = WgpuRendererRegistry::with_defaults();
        let text_system = BitmapTextSystem::new();
        let options = WalkOptions {
            viewport: Size::new(800.0, 600.0),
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
            root_backdrop: Some(Color::rgba(0.0, 0.0, 0.0, 0.0)),
            blend_space: BlendSpace::Linear,
        };
        let core = CoreMikui::new().child(
            Button::new("Cancel")
                .variant(ButtonVariant::Outline)
                .disabled(true),
        );
        let out = walk_app_tree(core.tree(), &registry, &options).expect("walk");

        let painted_fill = out
            .scene
            .primitives
            .iter()
            .find_map(|p| match p {
                Primitive::Quad(q) => Some(q.fill),
                _ => None,
            })
            .expect("disabled button must still paint a quad");

        // Exact, not approximate: `backdrop.a == 0.0` cancels the
        // backdrop's own contribution to `visible`'s own Porter-Duff
        // "over" entirely, leaving `visible.a == style.idle_fill.a`
        // exactly (compositing over nothing adds no opacity); scaling
        // that by `DISABLED_CSS_ALPHA_FACTOR` and compositing over the
        // same `a == 0.0` backdrop again leaves the final alpha exactly
        // `style.idle_fill.a * DISABLED_CSS_ALPHA_FACTOR`, not an
        // approximation of it.
        let expected = style.idle_fill.a * DISABLED_CSS_ALPHA_FACTOR;
        let tolerance = 1.0 / 255.0;
        assert!(
            (painted_fill.a - expected).abs() < tolerance,
            "a disabled Outline button's fill, composited against a genuinely transparent \
             window backdrop, must scale its own enabled coverage ({}) down by the CSS \
             `opacity: 0.5` group-opacity factor to {expected} — got alpha {} (the pre-fix \
             bug replaced the enabled coverage with the flat {DISABLED_CSS_ALPHA_FACTOR} \
             factor instead of scaling it, making a near-invisible disabled fill MORE \
             opaque than enabled)",
            style.idle_fill.a,
            painted_fill.a
        );
        assert!(
            painted_fill.a < style.idle_fill.a,
            "disabled dimming must make an already near-invisible fill even LESS visible, \
             never more — got enabled alpha {} and disabled alpha {}",
            style.idle_fill.a,
            painted_fill.a
        );
    }

    /// #558 vibrancy review round 8: a disabled `Button`'s fill and label
    /// overlap, so independently dimming each one and letting the GPU's
    /// normal per-primitive alpha blend run on each compounds coverage
    /// wherever they overlap (the review's own reproduction: two
    /// independently-dimmed `0.5`-alpha layers compose to `0.75`
    /// coverage, not the intended `0.5`) — and, over a translucent
    /// backdrop, each dimmed primitive also double-counts that backdrop a
    /// second time. `render_button`'s fix brackets the button's own
    /// fill/stroke/label in a `Scene::push_layer`/`pop_layer` span and
    /// paints them at their real, undimmed *enabled* colors inside it —
    /// this test is the regression guard directly on that wiring: the
    /// scene must carry the marker pair, opacity must be the real
    /// `DISABLED_CSS_ALPHA_FACTOR` (not a re-derived guess), and the
    /// bracketed quad/text colors must be the enabled-look colors, not
    /// the pre-dimmed ones `disabled_button_paints_dimmed_chrome_and_
    /// registers_a_blocker` already covers for the opaque/no-layer path.
    #[test]
    fn disabled_button_over_a_transparent_backdrop_brackets_its_chrome_in_a_layer_at_enabled_colors(
    ) {
        let text_system = BitmapTextSystem::new();
        let registry = WgpuRendererRegistry::with_defaults();
        let theme = WgpuTheme::default();
        let empty_scroll_offsets = HashMap::new();
        let options = WalkOptions {
            viewport: Size::new(800.0, 600.0),
            theme,
            text_system: &text_system,
            slug_font_id: None,
            slug_font_id_bold: None,
            slug_font_id_medium: None,
            caret_visible: true,
            focus_ring_fade_delta: 1.0,
            scroll_offsets: &empty_scroll_offsets,
            hovered_node: None,
            armed_node: None,
            focused_node: None,
            // A genuinely transparent window backdrop (ADR 0006's own
            // vibrancy case) and a renderer that can act on the marker —
            // together, exactly `render_button`'s own `use_layer` gate
            // (#558 vibrancy review round 8).
            root_backdrop: Some(Color::rgba(0.0, 0.0, 0.0, 0.0)),
            blend_space: BlendSpace::Linear,
        };
        let style = theme.button_style(ThemeButtonVariant::Default, ButtonSize::Default);

        let core = CoreMikui::new().child(
            Button::new("Save")
                .variant(ButtonVariant::Primary)
                .disabled(true),
        );
        let (out, _) = walk_app_tree_cached_with_capabilities(
            core.tree(),
            &registry,
            &options,
            &mut WalkCache::default(),
            true,
        )
        .expect("walk");

        let push_index = out
            .scene
            .primitives
            .iter()
            .position(|p| matches!(p, Primitive::PushLayer(_)))
            .expect("a disabled button over a transparent backdrop must push a layer");
        let pop_index = out
            .scene
            .primitives
            .iter()
            .position(|p| matches!(p, Primitive::PopLayer))
            .expect("every PushLayer must have a matching PopLayer");
        assert!(
            push_index < pop_index,
            "PushLayer must precede its own PopLayer"
        );

        let Primitive::PushLayer(marker) = &out.scene.primitives[push_index] else {
            unreachable!("checked above")
        };
        assert!(
            (marker.opacity - DISABLED_CSS_ALPHA_FACTOR).abs() < f32::EPSILON,
            "the layer's own opacity must be the real DISABLED_CSS_ALPHA_FACTOR \
             constant, not a re-derived or hardcoded guess — got {}",
            marker.opacity
        );

        let bracketed = &out.scene.primitives[push_index..=pop_index];
        let fill = bracketed
            .iter()
            .find_map(|p| match p {
                Primitive::Quad(q) => Some(q.fill),
                _ => None,
            })
            .expect("the button's own fill quad must be inside the layer bracket");
        let label = bracketed
            .iter()
            .find_map(|p| match p {
                Primitive::Text(t) => Some(t.style.color),
                _ => None,
            })
            .expect("the button's own label text must be inside the layer bracket");
        assert_eq!(
            fill, style.idle_fill,
            "inside the layer, the fill must be the real, undimmed enabled-look color — \
             dimming is applied once, at PopLayer's own composite, not baked into this \
             primitive"
        );
        assert_eq!(
            label, style.idle_label,
            "inside the layer, the label must be the real, undimmed enabled-look color"
        );
    }

    /// #558 vibrancy review round 8: a disabled `TextField`'s value text
    /// paints over its own fill, the same overlap-compounding shape as
    /// `Button`'s fill/label — `render_text_field` gets the identical
    /// `Scene::push_layer`/`pop_layer` treatment, gated the same way
    /// (`ctx.supports_disabled_layers && backdrop.a < 1.0`), per the
    /// user's own explicit decision to extend round 8's fix to `TextField`
    /// too in this PR (see the PR description's own "Review round 8"
    /// heading). The opacity carried on the marker is `DISABLED_ALPHA_FACTOR`
    /// — `TextField`'s own long-standing disabled-dim factor (#245/#270),
    /// distinct from `Button`'s `DISABLED_CSS_ALPHA_FACTOR` — proving the
    /// marker threads the right one through, not a shared hardcoded value.
    #[test]
    fn disabled_text_field_over_a_transparent_backdrop_brackets_its_chrome_in_a_layer_at_enabled_colors(
    ) {
        let text_system = BitmapTextSystem::new();
        let registry = WgpuRendererRegistry::with_defaults();
        let theme = WgpuTheme::default();
        let empty_scroll_offsets = HashMap::new();
        let options = WalkOptions {
            viewport: Size::new(800.0, 600.0),
            theme,
            text_system: &text_system,
            slug_font_id: None,
            slug_font_id_bold: None,
            slug_font_id_medium: None,
            caret_visible: true,
            focus_ring_fade_delta: 1.0,
            scroll_offsets: &empty_scroll_offsets,
            hovered_node: None,
            armed_node: None,
            focused_node: None,
            root_backdrop: Some(Color::rgba(0.0, 0.0, 0.0, 0.0)),
            blend_space: BlendSpace::Linear,
        };
        let enabled_style = theme.input_for_viewport_and_blend_space(
            false,
            800.0,
            BlendSpace::Linear,
            Color::rgba(0.0, 0.0, 0.0, 0.0),
        );

        let core =
            CoreMikui::new().child(mikui_core::components::TextField::new("hello").disabled(true));
        let (out, _) = walk_app_tree_cached_with_capabilities(
            core.tree(),
            &registry,
            &options,
            &mut WalkCache::default(),
            true,
        )
        .expect("walk");

        let push_index = out
            .scene
            .primitives
            .iter()
            .position(|p| matches!(p, Primitive::PushLayer(_)))
            .expect("a disabled text field over a transparent backdrop must push a layer");
        let pop_index = out
            .scene
            .primitives
            .iter()
            .position(|p| matches!(p, Primitive::PopLayer))
            .expect("every PushLayer must have a matching PopLayer");
        assert!(push_index < pop_index);

        let Primitive::PushLayer(marker) = &out.scene.primitives[push_index] else {
            unreachable!("checked above")
        };
        assert!(
            (marker.opacity - DISABLED_ALPHA_FACTOR).abs() < f32::EPSILON,
            "the layer's own opacity must be TextField's own DISABLED_ALPHA_FACTOR \
             constant, not Button's DISABLED_CSS_ALPHA_FACTOR or a hardcoded guess — \
             got {}",
            marker.opacity
        );

        let bracketed = &out.scene.primitives[push_index..=pop_index];
        let fill = bracketed
            .iter()
            .find_map(|p| match p {
                Primitive::Quad(q) => Some(q.fill),
                _ => None,
            })
            .expect("the field's own fill quad must be inside the layer bracket");
        let value_text = bracketed
            .iter()
            .find_map(|p| match p {
                Primitive::Text(t) if t.content == "hello" => Some(t.style.color),
                _ => None,
            })
            .expect("the field's own value text must be inside the layer bracket");
        assert_eq!(
            fill, enabled_style.fill,
            "inside the layer, the fill must be the real, undimmed enabled-look color"
        );
        assert_eq!(
            value_text, enabled_style.text_color,
            "inside the layer, the value text must be the real, undimmed enabled-look color"
        );
    }

    #[test]
    fn translucent_button_fallbacks_calibrate_once_from_named_tokens() {
        for mut theme in [WgpuTheme::light(), WgpuTheme::dark()] {
            // Distinct from primary and the built-in palette, with authored alpha.
            theme.tokens.button_default_active_fill = Color::rgba(0.25, 0.25, 0.25, 0.63);
            theme.tokens.accent = Color::rgba(0.65, 0.65, 0.65, 0.2);
            let default_fill = theme.tokens.button_default_active_fill;
            let ghost_fill = theme.tokens.accent.with_alpha(1.0).lerp(
                theme.tokens.accent.with_alpha(0.5),
                theme.tokens.input_idle_fill_opacity,
            );
            for backdrop in [
                Color::from_srgb(0.04, 0.04, 0.04),
                Color::from_srgb(1.0, 1.0, 1.0),
            ] {
                for blend_space in [BlendSpace::Linear, BlendSpace::SrgbDirect] {
                    for (variant, css_fill) in [
                        (ThemeButtonVariant::Default, default_fill),
                        (ThemeButtonVariant::Ghost, ghost_fill),
                    ] {
                        for armed in [false, true] {
                            let (_, fill, ..) = resolve_button_colors(
                                &theme,
                                variant,
                                ButtonSize::Default,
                                ButtonColorInput {
                                    resolved: &ResolvedStyle::default(),
                                    disabled: false,
                                    hovered: true,
                                    armed,
                                    highlighted: false,
                                    backdrop,
                                    blend_space,
                                },
                            );
                            if blend_space == BlendSpace::SrgbDirect {
                                assert_eq!(fill, css_fill, "encoded targets retain CSS alpha");
                            }
                            // Compare the visible composite with CSS, rather than
                            // reproducing the calibration helper in the assertion.
                            let visible = composite_over(fill, backdrop, blend_space);
                            let expected =
                                composite_over(css_fill, backdrop, BlendSpace::SrgbDirect);
                            for (actual, expected) in [
                                (visible.r, expected.r),
                                (visible.g, expected.g),
                                (visible.b, expected.b),
                                (visible.a, expected.a),
                            ] {
                                assert!((actual - expected).abs() < 1e-5,
                                    "{variant:?}/{blend_space:?} held={armed}: {visible:?} != {expected:?}");
                            }
                        }
                    }
                }
            }
            assert_eq!(theme.tokens.button_default_active_fill, default_fill);
            assert_eq!(theme.tokens.accent.a, 0.2);
        }
    }

    #[test]
    fn translucent_button_state_overrides_keep_authored_alpha() {
        use mikui_runtime::style::StateStyle;

        let mut theme = WgpuTheme::dark();
        theme.tokens.card_fill = Color::rgba(0.3, 0.4, 0.5, 0.37);
        theme.tokens.button_ghost_active_fill = Color::rgba(0.6, 0.5, 0.4, 0.61);
        let resolved = ResolvedStyle {
            hover: Some(StateStyle {
                background: Some(ColorRole::Accent),
                foreground: None,
            }),
            active: Some(StateStyle {
                background: Some(ColorRole::Card),
                foreground: None,
            }),
            ..ResolvedStyle::default()
        };
        for blend_space in [BlendSpace::Linear, BlendSpace::SrgbDirect] {
            for variant in [ThemeButtonVariant::Default, ThemeButtonVariant::Ghost] {
                for armed in [false, true] {
                    let (_, fill, ..) = resolve_button_colors(
                        &theme,
                        variant,
                        ButtonSize::Default,
                        ButtonColorInput {
                            resolved: &resolved,
                            disabled: false,
                            hovered: true,
                            armed,
                            highlighted: false,
                            backdrop: Color::from_srgb(1.0, 1.0, 1.0),
                            blend_space,
                        },
                    );
                    assert_eq!(
                        fill,
                        if armed {
                            theme.tokens.card_fill
                        } else {
                            theme.tokens.button_ghost_active_fill
                        }
                    );
                }
            }
        }
    }

    /// #492 review: `resolve_button_colors` must thread its real
    /// `ButtonColorInput::blend_space`/`backdrop` all the way into
    /// `WgpuTheme::button_style_for_blend_space`, not resolve `Outline`'s
    /// translucent fills through the context-free `button_style`
    /// default — a regression guard directly on the wiring the #492
    /// review actually found broken (`theme.rs`'s own
    /// `button_style_for_blend_space` unit tests only prove the
    /// resolver's *math* is correct; they call it directly and would all
    /// still pass even if this call site silently reverted to
    /// `theme.button_style(variant, size)`). Uses `tokens.surface` (not
    /// `card_fill`) as the backdrop and `BlendSpace::SrgbDirect` (not
    /// `Linear`) specifically because both are the *non-default* choice
    /// `button_style`'s own fallback would get wrong.
    #[test]
    fn resolve_button_colors_outline_resolves_against_the_real_blend_space_and_backdrop() {
        let theme = WgpuTheme::dark();
        let backdrop = theme.tokens.surface;
        assert_ne!(
            backdrop, theme.tokens.card_fill,
            "sanity: fixture must actually distinguish the two backdrops \
             for this test to mean anything"
        );
        let resolved = ResolvedStyle::default();

        let (_, hovered_fill, ..) = resolve_button_colors(
            &theme,
            ThemeButtonVariant::Outline,
            ButtonSize::Default,
            ButtonColorInput {
                resolved: &resolved,
                disabled: false,
                hovered: true,
                armed: false,
                highlighted: false,
                backdrop,
                blend_space: BlendSpace::SrgbDirect,
            },
        );
        let expected_hover = theme
            .button_style_for_blend_space(
                ThemeButtonVariant::Outline,
                ButtonSize::Default,
                BlendSpace::SrgbDirect,
                backdrop,
            )
            .active_fill;
        assert_eq!(
            hovered_fill, expected_hover,
            "resolve_button_colors's hovered fill must match the real \
             blend_space/backdrop resolution exactly"
        );
        let wrong_default_hover = theme
            .button_style(ThemeButtonVariant::Outline, ButtonSize::Default)
            .active_fill;
        assert_ne!(
            hovered_fill, wrong_default_hover,
            "regression guard: if this call site reverts to the context-\
             free button_style default, this must fail — proves the real \
             blend_space/backdrop actually reaches the paint path"
        );

        let (_, idle_fill, ..) = resolve_button_colors(
            &theme,
            ThemeButtonVariant::Outline,
            ButtonSize::Default,
            ButtonColorInput {
                resolved: &resolved,
                disabled: false,
                hovered: false,
                armed: false,
                highlighted: false,
                backdrop,
                blend_space: BlendSpace::SrgbDirect,
            },
        );
        let expected_idle = theme
            .button_style_for_blend_space(
                ThemeButtonVariant::Outline,
                ButtonSize::Default,
                BlendSpace::SrgbDirect,
                backdrop,
            )
            .idle_fill;
        assert_eq!(
            idle_fill, expected_idle,
            "resolve_button_colors's idle fill must match the real \
             blend_space/backdrop resolution exactly, same as hover's own \
             check above"
        );
        let wrong_default_idle = theme
            .button_style(ThemeButtonVariant::Outline, ButtonSize::Default)
            .idle_fill;
        assert_ne!(
            idle_fill, wrong_default_idle,
            "regression guard for idle, same reasoning as hover's own \
             check above"
        );
    }

    /// #533 review P2: `resolve_button_colors`'s disabled stroke must use
    /// `StrokeDrawShape::Combined`, matching `render_button`'s own
    /// unconditional combined-`Quad` chrome, regardless of whether this
    /// crate's `slug` feature is compiled in — `disabled_stroke_color`'s
    /// old `#[cfg(feature = "slug")]` fork wrongly picked
    /// `SeparateCrossDraw` instead whenever `slug` was on (this crate's
    /// own default feature), silently mis-computing every tree-walked
    /// disabled border-carrying button's stroke. `Outline`'s translucent
    /// idle fill/stroke (the same category of color the #533 issue itself
    /// was filed against) makes the two formulas diverge, so this test is
    /// non-vacuous: it would catch a regression back to the cfg-based
    /// dispatch even though this file never names the `slug` feature.
    #[test]
    fn resolve_button_colors_disabled_stroke_always_uses_the_combined_quad_formula() {
        let theme = WgpuTheme::dark();
        let backdrop = theme.tokens.surface;
        let resolved = ResolvedStyle::default();

        let (style, _, stroke_color, ..) = resolve_button_colors(
            &theme,
            ThemeButtonVariant::Outline,
            ButtonSize::Default,
            ButtonColorInput {
                resolved: &resolved,
                disabled: true,
                hovered: false,
                armed: false,
                highlighted: false,
                backdrop,
                blend_space: BlendSpace::SrgbDirect,
            },
        );

        let idle_style = theme.button_style_for_blend_space(
            ThemeButtonVariant::Outline,
            ButtonSize::Default,
            BlendSpace::SrgbDirect,
            backdrop,
        );
        let visible_fill = composite_over(idle_style.idle_fill, backdrop, BlendSpace::SrgbDirect);
        let expected = disabled_stroke_color(
            idle_style.idle_stroke,
            idle_style.idle_fill,
            visible_fill,
            backdrop,
            BlendSpace::SrgbDirect,
            StrokeDrawShape::Combined,
        );
        assert_eq!(
            stroke_color, expected,
            "resolve_button_colors must compute its disabled stroke via \
             StrokeDrawShape::Combined, matching render_button's own \
             always-one-combined-Quad geometry"
        );

        let wrong_shape = disabled_stroke_color(
            idle_style.idle_stroke,
            idle_style.idle_fill,
            visible_fill,
            backdrop,
            BlendSpace::SrgbDirect,
            StrokeDrawShape::SeparateCrossDraw,
        );
        assert_ne!(
            stroke_color, wrong_shape,
            "sanity: Outline's translucent idle fill/stroke must actually \
             make Combined and SeparateCrossDraw diverge on SrgbDirect, or \
             this test would pass even with the old, wrong cfg-based fork \
             reinstated"
        );
        assert_eq!(
            style.idle_stroke, idle_style.idle_stroke,
            "sanity: fixture's style must match the one resolve_button_colors \
             itself resolved"
        );
    }

    /// #506 review round 8's own merge-bar test: on this crate's native,
    /// `BlendSpace::Linear` path, a 50%-opaque white `Card` fill over a
    /// black root backdrop must bake the ambient-backdrop cascade
    /// (`render_card`'s `composite_over(card_fill, ctx.current_background,
    /// ctx.blend_space)`) to the physically-correct linear-light result
    /// (~188/255), not the sRGB-direct one (128/255) round 7's blanket
    /// "always sRGB" claim would have produced — the exact bug the review
    /// flagged (a real, visible mismatch against what this renderer
    /// actually displays, not a hypothetical). Wraps a disabled `Outline`
    /// button, whose near-transparent idle fill (~0.007 alpha in the
    /// default dark theme) lets the baked backdrop dominate the painted
    /// fill almost entirely, the same `Outline`-translucency trick
    /// `disabled_dim_uses_the_real_native_clear_color_as_root_backdrop`
    /// uses just above.
    #[test]
    fn disabled_dim_bakes_a_translucent_card_backdrop_in_linear_light_on_the_native_path() {
        let mut theme = WgpuTheme::dark();
        theme.tokens.card_fill = Color::from_srgb_a(1.0, 1.0, 1.0, 0.5);
        assert_eq!(
            theme.tokens.card_fill.a, 0.5,
            "sanity: card_fill must actually carry the 50% alpha this test exercises"
        );
        let black = Color::from_srgb(0.0, 0.0, 0.0);

        let fg_linear = crate::types::srgb_to_linear(1.0);
        let bg_linear = crate::types::srgb_to_linear(0.0);
        let linear_target = crate::types::linear_to_srgb(fg_linear * 0.5 + bg_linear * 0.5);
        let srgb_direct_wrong = 1.0_f32 * 0.5 + 0.0 * 0.5;
        assert!(
            (linear_target - srgb_direct_wrong).abs() > 0.1,
            "sanity: the linear-light target (~{}/255) and the sRGB-direct one \
             (~{}/255) must differ enough for a 2/255 tolerance to tell them apart",
            linear_target * 255.0,
            srgb_direct_wrong * 255.0
        );

        let registry = WgpuRendererRegistry::with_defaults();
        let text_system = BitmapTextSystem::new();
        let options = WalkOptions {
            viewport: Size::new(800.0, 600.0),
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
            root_backdrop: Some(black),
            blend_space: BlendSpace::Linear,
        };
        let core = CoreMikui::new().child(
            Card::new().child(
                Button::new("Cancel")
                    .variant(ButtonVariant::Outline)
                    .disabled(true),
            ),
        );
        let out = walk_app_tree(core.tree(), &registry, &options).expect("walk");

        let painted_fill = out
            .scene
            .primitives
            .iter()
            .filter_map(|p| match p {
                Primitive::Quad(q) => Some(q.fill),
                _ => None,
            })
            .next_back()
            .expect("disabled Outline button must still paint a quad");

        let tolerance = 2.0 / 255.0;
        assert!(
            (painted_fill.r - linear_target).abs() < tolerance,
            "fill {painted_fill:?} must match the physically-correct linear-light \
             backdrop bake (~{}/255), got {}/255",
            linear_target * 255.0,
            painted_fill.r * 255.0
        );
        assert!(
            (painted_fill.r - srgb_direct_wrong).abs() > 30.0 / 255.0,
            "fill {painted_fill:?} must land far from the wrong sRGB-direct bake \
             (~{}/255) round 7's blanket claim would have produced",
            srgb_direct_wrong * 255.0
        );
    }

    #[test]
    fn disabled_silhouette_blocks_underlying_action_but_not_clipped_corners() {
        use std::{cell::Cell, rc::Rc};
        let fired = Rc::new(Cell::new(0));
        let counter = fired.clone();
        let core = CoreMikui::new()
            .child(Button::new("Behind").on_press(move || counter.set(counter.get() + 1)))
            .child(
                Button::new("Disabled")
                    .disabled(true)
                    .on_press(|| panic!("disabled")),
            );
        let out = walk(&core);
        let blocker = out
            .hit_tests
            .iter()
            .find(|entry| entry.disabled)
            .unwrap()
            .clone();
        let mut behind = out
            .hit_tests
            .iter()
            .find(|entry| !entry.disabled)
            .unwrap()
            .clone();
        // Compose overlapping painted regions as an embedding/overlay host
        // can, retaining the walker's actual disabled silhouette and radii.
        behind.rect = Rect::new(
            Point::new(blocker.rect.origin.x - 10.0, blocker.rect.origin.y - 10.0),
            Size::new(
                blocker.rect.size.width + 20.0,
                blocker.rect.size.height + 20.0,
            ),
        );
        behind.corner_radii = CornerRadii::all(0.0);
        let entries = [behind.clone(), blocker.clone()];
        let center = Point::new(
            blocker.rect.origin.x + blocker.rect.size.width * 0.5,
            blocker.rect.origin.y + blocker.rect.size.height * 0.5,
        );
        let corner = Point::new(blocker.rect.origin.x + 0.1, blocker.rect.origin.y + 0.1);
        let outside = Point::new(blocker.rect.origin.x + 10.0, blocker.rect.origin.y - 1.0);
        let mut pointer = pointer::PointerState::default();
        assert!(pointer::hit_test(&entries, center).is_none());
        assert!(pointer.on_press(&entries, center).is_none());
        assert!(pointer.on_release(&entries, center).is_none());
        assert_eq!(fired.get(), 0);
        // The underlying action remains reachable through unpainted corners
        // and outside the disabled silhouette (no disabled touch padding).
        for point in [corner, outside] {
            assert_eq!(pointer.on_press(&entries, point), Some(behind.node));
            let hit = pointer.on_release(&entries, point).unwrap();
            core.tree().actions().fire(hit.action.unwrap());
        }
        assert_eq!(fired.get(), 2);
        // A press armed underneath before the blocker appears cannot fire.
        pointer.on_press(&[behind.clone()], center);
        assert!(pointer.on_release(&entries, center).is_none());
        // A later active entry still wins in paint order.
        assert_eq!(
            pointer::hit_test(&[blocker, behind.clone()], center)
                .unwrap()
                .node,
            behind.node
        );
    }

    #[test]
    fn card_foreground_inherits_explicit_role_and_restores_siblings() {
        let core = CoreMikui::new()
            .child(
                Card::new()
                    .class("text-muted-foreground")
                    .child(View::new().child(CoreText::new("inherited")))
                    .child(CoreText::new("own").class("text-foreground")),
            )
            .child(Card::new().child(CoreText::new("default")))
            .child(CoreText::new("outside"));
        let out = walk(&core);
        let texts = text_primitives(&out.scene);
        let theme = WgpuTheme::default();
        assert_eq!(
            texts[0].style.color,
            color_role_foreground(ColorRole::MutedForeground, &theme)
        );
        assert_eq!(
            texts[1].style.color,
            color_role_foreground(ColorRole::Foreground, &theme)
        );
        assert_eq!(texts[2].style.color, theme.tokens.surface_foreground);
        assert_eq!(texts[3].style.color, theme.body_style().color);
    }

    /// #352: `Accent`/`AccentForeground` must resolve to a themed color
    /// rather than silently falling back to a generic default, the same
    /// way `Card`/`CardForeground` already do above.
    #[test]
    fn accent_color_role_resolves_to_a_themed_color() {
        let theme = WgpuTheme::default();
        assert_eq!(
            color_role_fill(ColorRole::Accent, &theme),
            theme.tokens.button_ghost_active_fill,
        );
        assert_eq!(
            color_role_foreground(ColorRole::AccentForeground, &theme),
            theme.tokens.surface_foreground,
        );
    }

    /// Regression (#186 review): widening the touch target must not widen
    /// the *rounded-corner* exclusion test too — a click in the chamfered-off
    /// corner sliver of the painted silhouette must still miss, exactly as
    /// it did before the touch-target floor existed, even though that same
    /// click now falls well inside the widened bounding box. A click
    /// strictly outside the painted rect but inside the touch-target
    /// padding must still hit.
    #[test]
    fn button_hit_test_preserves_rounded_corner_while_widening_touch_target() {
        let core = CoreMikui::new().child(
            Button::new("Ok")
                .variant(ButtonVariant::Primary)
                .on_press(|| {}),
        );
        let out = walk(&core);
        let rect = out.layouts[0].rect;
        assert!(
            rect.size.height < MIN_TOUCH_TARGET_PX,
            "this test only means something below the touch-target floor"
        );

        // 1px inside the painted rect's top-left corner — inside its
        // bounding box, but outside the rounded silhouette's quarter-circle
        // (default `radius_card` is 8px, far bigger than a 1px offset).
        let corner_sliver = Point::new(rect.origin.x + 1.0, rect.origin.y + 1.0);
        assert!(
            pointer::hit_test(&out.hit_tests, corner_sliver).is_none(),
            "a click in the painted button's own rounded-off corner must \
             still miss, touch-target floor or not"
        );

        // Directly above the button's horizontal center, 2px above its top
        // edge: outside the painted rect entirely, but inside the widened
        // touch target (which extends it toward the 44px floor).
        let padding_above = Point::new(rect.origin.x + rect.size.width * 0.5, rect.origin.y - 2.0);
        let hit = pointer::hit_test(&out.hit_tests, padding_above)
            .expect("a click just above the button must land in its widened touch target");
        assert_eq!(hit.node, out.layouts[0].node);
        assert!(hit.action.is_some());

        // Well above even the widened touch target: must still miss.
        let far_above = Point::new(rect.origin.x + rect.size.width * 0.5, rect.origin.y - 20.0);
        assert!(pointer::hit_test(&out.hit_tests, far_above).is_none());

        // Regression (review round 2): a point exactly ON the painted
        // rect's own boundary, in the near-corner sliver, used to hit the
        // padding strip instead of correctly falling through to rect's
        // own (rejecting) corner-exclusion test — because the strip's
        // near edge landed exactly on that shared line and both
        // `rect_contains` checks are inclusive. All four corners, right
        // on the boundary, must still miss.
        let top_edge_near_left_corner = Point::new(rect.origin.x + 1.0, rect.origin.y);
        let top_edge_near_right_corner = Point::new(rect.width_end() - 1.0, rect.origin.y);
        let bottom_edge_near_left_corner = Point::new(rect.origin.x + 1.0, rect.height_end());
        let bottom_edge_near_right_corner = Point::new(rect.width_end() - 1.0, rect.height_end());
        for point in [
            top_edge_near_left_corner,
            top_edge_near_right_corner,
            bottom_edge_near_left_corner,
            bottom_edge_near_right_corner,
        ] {
            assert!(
                pointer::hit_test(&out.hit_tests, point).is_none(),
                "a click on rect's own boundary, in the near-corner sliver, \
                 must still miss: {point:?}"
            );
        }

        // Just past the inset, still inside the widened padding strip:
        // must still hit (the inset must not eat the whole strip).
        let padding_just_past_inset = Point::new(
            rect.origin.x + rect.size.width * 0.5,
            rect.origin.y - PADDING_STRIP_INSET_PX - 0.5,
        );
        let hit = pointer::hit_test(&out.hit_tests, padding_just_past_inset)
            .expect("a click just past the inset must still land in the padding strip");
        assert_eq!(hit.node, out.layouts[0].node);
    }

    #[test]
    fn nested_views_stack_children_vertically_with_advancing_cursor() {
        let core = CoreMikui::new().child(
            View::new()
                .child(CoreText::new("a").variant(TextVariant::Body))
                .child(CoreText::new("b").variant(TextVariant::Body)),
        );
        let out = walk(&core);
        let texts = text_primitives(&out.scene);
        assert_eq!(texts.len(), 2);
        assert!(
            texts[1].rect.origin.y > texts[0].rect.origin.y,
            "second sibling must be below the first; got {} and {}",
            texts[0].rect.origin.y,
            texts[1].rect.origin.y
        );
    }

    #[test]
    fn hidden_class_skips_node_emission() {
        let core = CoreMikui::new().child(
            View::new()
                .child(CoreText::new("visible").variant(TextVariant::Body))
                .child(
                    CoreText::new("invisible")
                        .variant(TextVariant::Body)
                        .class("hidden"),
                ),
        );
        let out = walk(&core);
        let contents: Vec<&str> = text_primitives(&out.scene)
            .iter()
            .map(|t| t.content.as_str())
            .collect();
        assert!(contents.contains(&"visible"));
        assert!(!contents.contains(&"invisible"));
    }

    #[test]
    fn sm_block_override_shows_a_hidden_node_at_and_above_the_sm_breakpoint() {
        // #473: the general `sm:`/`md:` mechanism `mikui-runtime` just
        // gained, exercised end to end through the walker's own paint-time
        // hidden check (`walk_children`'s `node.resolved.at_viewport(...)
        // .hidden`) — not just `mikui_layout`'s rect-producing pass. Below
        // `sm:` (`mikui_runtime::BREAKPOINT_SM_PX`, 640px) the base
        // `hidden` wins and the node must not be painted at all; at/above
        // it, `sm:block` wins and it must be.
        let core = CoreMikui::new().child(
            CoreText::new("responsive")
                .variant(TextVariant::Body)
                .class("hidden sm:block"),
        );

        let narrow = walk_with_viewport(&core, Size::new(600.0, 400.0));
        let narrow_contents: Vec<&str> = text_primitives(&narrow.scene)
            .iter()
            .map(|t| t.content.as_str())
            .collect();
        assert!(!narrow_contents.contains(&"responsive"));

        let wide = walk_with_viewport(&core, Size::new(1024.0, 400.0));
        let wide_contents: Vec<&str> = text_primitives(&wide.scene)
            .iter()
            .map(|t| t.content.as_str())
            .collect();
        assert!(wide_contents.contains(&"responsive"));
    }

    #[test]
    fn hit_entries_appear_in_paint_order() {
        // Two buttons sibling-stacked; paint order is top-down. Input
        // router iterates in reverse for topmost-wins, so paint order
        // here is the canonical order under tests.
        let core = CoreMikui::new()
            .child(Button::new("first").on_press(|| {}))
            .child(Button::new("second").on_press(|| {}));
        let out = walk(&core);
        // Each button contributes one *exact* entry (the unexpanded,
        // rounded-corner-aware silhouette, uniquely identified by its
        // unwidened `BUTTON_HEIGHT_PX` height — see
        // `button_hit_test_preserves_rounded_corner_while_widening_touch_target`)
        // plus zero or more touch-target padding strips (#186); compare
        // only the exact entries for paint order, since the strip count is
        // an implementation detail orthogonal to this test's intent.
        let exact: Vec<_> = out
            .hit_tests
            .iter()
            .filter(|h| h.rect.size.height == BUTTON_HEIGHT_PX)
            .collect();
        assert_eq!(exact.len(), 2);
        assert!(exact[1].rect.origin.y > exact[0].rect.origin.y);
    }

    #[test]
    fn walk_app_tree_returns_a_walk_output() {
        // Smoke that the round-10 §"Concrete Shape" return type holds:
        // a single struct with scene/hit_tests/layouts, not three out
        // parameters.
        let core = CoreMikui::new().child(Button::new("Ok").on_press(|| {}));
        let out = walk(&core);
        // All three fields are populated for this tree.
        assert!(!out.scene.primitives.is_empty());
        assert!(!out.hit_tests.is_empty());
        assert!(!out.layouts.is_empty());
    }

    fn walk_with_theme(core: &CoreMikui, theme: WgpuTheme) -> WalkOutput {
        let registry = WgpuRendererRegistry::with_defaults();
        let text_system = BitmapTextSystem::new();
        let options = WalkOptions {
            viewport: Size::new(800.0, 600.0),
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
        walk_app_tree(core.tree(), &registry, &options).expect("walk")
    }

    #[test]
    fn custom_widget_metrics_reach_retained_layout_and_paint() {
        use crate::theme::FontMetrics;
        use mikui_core::components::{Badge, BadgeSize, Slider};

        let core = CoreMikui::new()
            .child(Button::new("Custom button"))
            .child(Badge::new("Small badge").size(BadgeSize::Sm))
            .child(Slider::new());
        let default = walk(&core);
        let mut theme = WgpuTheme::default();
        let spacing = &mut theme.tokens.spacing;
        spacing.button_height = 44.0;
        spacing.button_padding_x = 25.0;
        spacing.button_label = FontMetrics {
            font_size_px: 19.0,
            line_height_px: 26.0,
        };
        spacing.badge_sm.padding = Insets::symmetric(11.0, 4.0);
        spacing.badge_sm.label = FontMetrics {
            font_size_px: 16.0,
            line_height_px: 20.0,
        };
        spacing.slider_thumb_diameter = 22.0;
        spacing.slider_hit_padding = 13.0;
        let out = walk_with_theme(&core, theme);
        theme.tokens.spacing.button_padding_x = 16.0;
        let default_padding = walk_with_theme(&core, theme);

        let labels = text_primitives(&out.scene);
        let button = out.layouts[0].rect;
        assert!(default_padding.layouts[0].rect.size.width > default.layouts[0].rect.size.width);
        assert_eq!(
            button.size.width,
            default_padding.layouts[0].rect.size.width + 18.0
        );
        assert_eq!(button.size.height, 44.0);
        assert_eq!(labels[0].style.font_size_px, 19.0);
        assert_eq!(labels[0].rect.size.height, 26.0);

        let badge = out.layouts[1].rect;
        assert!(badge.size.width > default.layouts[1].rect.size.width + 10.0);
        assert_eq!(badge.size.height, 28.0);
        assert_eq!(labels[1].rect.origin.x, badge.origin.x + 11.0);
        assert_eq!(labels[1].style.font_size_px, 16.0);
        assert_eq!(labels[1].rect.size.height, 20.0);

        let slider = &out.layouts[2];
        assert_eq!(slider.rect.size.height, 34.0);
        let hit = out
            .hit_tests
            .iter()
            .find(|h| h.node == slider.node)
            .unwrap();
        let track = hit.value_rect.unwrap();
        assert_eq!(track.size.height, 6.0);
        assert_eq!(hit.rect.size.height, 34.0);
        assert_eq!(hit.rect.size.width, track.size.width + 30.0);
        assert_eq!(
            painted_slider_thumb(&out.scene, theme.retained_slider()).size,
            Size::new(24.0, 24.0)
        );
    }

    #[test]
    fn oversized_slider_thumb_is_hittable_at_both_vertical_edges() {
        let core = CoreMikui::new().child(mikui_core::components::Slider::new().value(0.5));
        let default = walk(&core);
        let mut theme = WgpuTheme::default();
        theme.tokens.spacing.slider_thumb_diameter = 32.0;
        let out = walk_with_theme(&core, theme);

        assert_eq!(out.layouts[0].rect.size.height, 40.0);
        assert_eq!(out.hit_tests[0].rect, out.layouts[0].rect);
        let track = out.hit_tests[0].value_rect.unwrap();
        let thumb = painted_slider_thumb(&out.scene, theme.retained_slider());
        let center_x = thumb.origin.x + thumb.size.width * 0.5;
        assert_eq!(default.layouts[0].rect.size.height, 24.0);
        assert_eq!(thumb.size.height, 34.0);
        for y in [thumb.origin.y, thumb.height_end()] {
            let point = Point::new(center_x, y);
            let hit = crate::pointer::hit_test(&out.hit_tests, point).expect("thumb edge hit");
            assert_eq!(hit.node, out.layouts[0].node);
            assert_eq!(hit.value_rect, Some(track));
        }
    }

    fn painted_slider_thumb(scene: &Scene, style: crate::theme::SliderStyle) -> Rect {
        scene
            .primitives
            .iter()
            .filter_map(|primitive| match primitive {
                Primitive::Quad(quad) if quad.fill == style.thumb_fill => Some(quad.rect),
                #[cfg(feature = "slug")]
                Primitive::VectorPath(path)
                | Primitive::VectorPathWithBorder { fill: path, .. }
                    if path.fill_color == Some(style.thumb_fill) =>
                {
                    let bounds = path.path.bounds;
                    let scale = path.scale_px_per_unit;
                    Some(Rect::new(
                        Point::new(path.origin_px[0], path.origin_px[1]),
                        Size::new(bounds.width() * scale, bounds.height() * scale),
                    ))
                }
                _ => None,
            })
            .find(|rect| {
                (rect.size.width - style.thumb_diameter).abs() < 0.01
                    && (rect.size.height - style.thumb_diameter).abs() < 0.01
            })
            .expect("painted slider thumb")
    }

    fn quads(scene: &Scene) -> Vec<&Quad> {
        scene
            .primitives
            .iter()
            .filter_map(|p| match p {
                Primitive::Quad(q) => Some(q),
                _ => None,
            })
            .collect()
    }

    /// `bg-card` used to parse into `ResolvedStyle::background` and then
    /// go nowhere — the wgpu walker never consumed it, so a card-styled
    /// `View` painted no background at all (issue #205). It must now
    /// paint the themed card fill, behind its children in paint order.
    #[test]
    fn bg_card_class_paints_the_themed_card_fill_behind_its_children() {
        let core = CoreMikui::new().child(
            View::new()
                .class("bg-card")
                .child(CoreText::new("inside").variant(TextVariant::Body)),
        );
        let theme = WgpuTheme::default();
        let out = walk_with_theme(&core, theme);

        let card_quads = quads(&out.scene)
            .into_iter()
            .filter(|q| q.fill == theme.tokens.card_fill)
            .count();
        assert_eq!(
            card_quads, 1,
            "bg-card must paint exactly one quad filled with the theme's card_fill token"
        );

        let bg_pos = out
            .scene
            .primitives
            .iter()
            .position(|p| matches!(p, Primitive::Quad(q) if q.fill == theme.tokens.card_fill))
            .expect("card background quad");
        let text_pos = out
            .scene
            .primitives
            .iter()
            .position(|p| matches!(p, Primitive::Text(t) if t.content == "inside"))
            .expect("child text");
        assert!(
            bg_pos < text_pos,
            "the card background must paint before (behind) its child text"
        );
    }

    /// A `View`'s own `text-*` class (no `Text`-node class of its own)
    /// must cascade to child `Text` nodes — the same inheritance
    /// `mikui-web` gets for free from the CSS cascade.
    #[test]
    fn foreground_role_on_a_view_cascades_to_untagged_child_text() {
        let core = CoreMikui::new().child(
            View::new()
                .class("bg-card text-card-foreground")
                .child(CoreText::new("inherits").variant(TextVariant::Body)),
        );
        let theme = WgpuTheme::default();
        let out = walk_with_theme(&core, theme);

        let text = text_primitives(&out.scene)[0];
        assert_eq!(
            text.style.color,
            color_role_foreground(ColorRole::CardForeground, &theme),
            "text with no color class of its own must inherit the ancestor's text-card-foreground"
        );
    }

    /// A `Text` node's own `text-*` class wins over any ancestor role.
    #[test]
    fn foreground_role_on_the_text_node_itself_overrides_the_ancestor() {
        let core = CoreMikui::new().child(
            View::new().class("bg-card text-card-foreground").child(
                CoreText::new("overridden")
                    .variant(TextVariant::Body)
                    .class("text-muted-foreground"),
            ),
        );
        let theme = WgpuTheme::default();
        let out = walk_with_theme(&core, theme);

        let text = text_primitives(&out.scene)[0];
        assert_eq!(
            text.style.color,
            color_role_foreground(ColorRole::MutedForeground, &theme),
        );
    }

    /// #179 acceptance criterion #1: "menus, HUD and settings stay readable
    /// and unclipped at every listed size, at 1x/2x/3x scale factors."
    ///
    /// `WgpuApp` folds `ui_scale` into the viewport it hands this walker
    /// (`viewport = physical / (scale_factor * ui_scale)`, ADR 0006
    /// §"UI-scale setting") — so, from the walker's point of view, "every
    /// listed size at 1x/2x/3x" is exactly "every listed size divided by
    /// 1/2/3". This walks a small realistic menu (a heading + two short
    /// buttons — representative content, not an unbounded stress string)
    /// at that full size x scale matrix and asserts every laid-out rect
    /// stays inside the viewport, and every text run's wrapped width stays
    /// inside its own rect. The ~390x844 phone-portrait size is excluded —
    /// the issue ties it to the WASM/mobile gate tracked separately (#180).
    ///
    /// This intentionally does not cover arbitrarily long content: a
    /// button's width (`BUTTON_PADDING_X_PX` + label width) is not clamped
    /// to `content_width`, and there is no scroll area yet (#194, an
    /// existing, orthogonal gap predating this issue) — long enough content
    /// at a small enough effective viewport can still overflow. That is a
    /// pre-existing limitation of the fixed-size walker, not something
    /// `ui_scale` introduces; `ui_scale` just makes the effective viewport
    /// smaller, the same way a narrow physical window already could.
    #[test]
    fn menu_content_stays_within_the_viewport_across_the_179_acceptance_matrix() {
        let logical_sizes = [(1280.0_f32, 800.0_f32), (1280.0, 720.0), (3440.0, 1440.0)];
        let ui_scales = [1.0_f32, 2.0, 3.0];
        let text_system = BitmapTextSystem::new();
        // Tracks the most lines any text in the matrix actually wrapped
        // into, so the test can confirm it exercised wrapping at all
        // (see the `assert!` after the loops) rather than passing because
        // "Display & resolution settings" happened to always fit on one
        // line — which would make every assertion below pass trivially.
        let mut max_runs_seen = 0usize;

        for (width, height) in logical_sizes {
            for ui_scale in ui_scales {
                let viewport = Size::new(width / ui_scale, height / ui_scale);
                let core = CoreMikui::new().child(
                    View::new()
                        // A realistic settings heading, long enough to
                        // actually need wrapping at the narrowest
                        // size/ui_scale combo in this matrix — "Settings"
                        // alone never would have exercised the wrap path
                        // at all, so it couldn't have caught the #182
                        // wrap-vs-#179-layout mismatch this test guards.
                        .child(
                            CoreText::new("Display & resolution settings")
                                .variant(TextVariant::Heading1),
                        )
                        .child(
                            Button::new("Save")
                                .variant(ButtonVariant::Primary)
                                .on_press(|| {}),
                        )
                        .child(
                            Button::new("Cancel")
                                .variant(ButtonVariant::Outline)
                                .on_press(|| {}),
                        ),
                );
                let registry = WgpuRendererRegistry::with_defaults();
                let options = WalkOptions {
                    viewport,
                    theme: WgpuTheme::default(),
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
                let out = walk_app_tree(core.tree(), &registry, &options).expect("walk");

                for layout in &out.layouts {
                    assert!(
                        layout.rect.origin.x + layout.rect.size.width <= viewport.width + 0.5,
                        "node {:?} rect {:?} overflows viewport width {} \
                         at {width}x{height} @ ui_scale {ui_scale}",
                        layout.node,
                        layout.rect,
                        viewport.width
                    );
                    // Vertical containment, not just horizontal: the last
                    // sibling's bottom edge is the walker's own running
                    // `cursor_y`, so this also catches an estimate that
                    // reserves too little height for a wrapped heading
                    // (the overflow would show up as the *next* sibling
                    // sitting off the bottom of the viewport, not as the
                    // heading's own rect).
                    assert!(
                        layout.rect.origin.y + layout.rect.size.height <= viewport.height + 0.5,
                        "node {:?} rect {:?} overflows viewport height {} \
                         at {width}x{height} @ ui_scale {ui_scale}",
                        layout.node,
                        layout.rect,
                        viewport.height
                    );
                }

                for text in text_primitives(&out.scene) {
                    let spec = LayoutSpec {
                        font_id: FontId::BITMAP,
                        font_generation: 0,
                        font_size_px: text.style.font_size_px,
                        line_height_px: text.style.line_height_px,
                        align: map_align(text.style.align),
                        // `None` here mirrors the real wrap pass, not the
                        // renderer's clamp — `max_lines` is asserted
                        // separately below, against the renderer's own
                        // formula, so this test fails if the walker's
                        // line-count *estimate* (`render_text`'s call to
                        // `estimate_text_line_count`) ever falls short of
                        // what the text system actually produces.
                        max_lines: None,
                        hinting: HintingMode::None,
                        variations: VariationSettings::empty(),
                        synthesis_flags: 0,
                    };
                    let runs = text_system.layout(&text.content, &spec, Some(text.rect.size.width));
                    max_runs_seen = max_runs_seen.max(runs.len());
                    let line_height = text.style.line_height_px.max(1.0);
                    let rendered_max_lines =
                        ((text.rect.size.height / line_height).floor() as usize).max(1);
                    assert!(
                        runs.len() <= rendered_max_lines,
                        "text {:?} wraps into {} lines but render_text's rect \
                         (height {}) only reserved {} — tessellate_text will \
                         silently drop the rest at {width}x{height} @ ui_scale {ui_scale}",
                        text.content,
                        runs.len(),
                        text.rect.size.height,
                        rendered_max_lines
                    );
                    for run in &runs {
                        for glyph in &run.glyphs {
                            let right_edge = run.origin_x_px + glyph.x_px + glyph.x_advance_px;
                            assert!(
                                right_edge <= text.rect.size.width + 0.5,
                                "text {:?} wraps past its own rect width {} \
                                 (glyph right edge {right_edge}) at {width}x{height} @ ui_scale {ui_scale}",
                                text.content,
                                text.rect.size.width
                            );
                        }
                    }
                }
            }
        }

        assert!(
            max_runs_seen > 1,
            "the matrix never produced a wrapped (multi-line) text run — \
             this test would pass even if render_text's line-count \
             reservation were reverted to always exactly one line, so it \
             isn't actually exercising the wrap path it claims to guard"
        );
    }

    /// Acceptance criterion #205.2, exercised end-to-end through the real
    /// declarative tree + walker path (not just the resolver unit tests
    /// in `theme.rs`): the identical tree, walked through the identical
    /// `walk_app_tree`/`render_view`/`render_text` code, must render a
    /// different background and text color when only the `WgpuTheme`
    /// swaps — no call site above the walk changes.
    #[test]
    fn swapping_the_theme_changes_rendered_colors_with_no_tree_change() {
        let core = CoreMikui::new().child(
            View::new()
                .class("bg-card text-card-foreground")
                .child(CoreText::new("swap me").variant(TextVariant::Body)),
        );

        let default_theme = WgpuTheme::default();
        let mut swapped = WgpuTheme::default();
        swapped.tokens.card_fill = Color::rgba(0.9, 0.1, 0.1, 1.0);
        swapped.tokens.surface_foreground = Color::rgba(0.1, 0.9, 0.1, 1.0);
        assert_ne!(
            default_theme, swapped,
            "the two themes must actually differ"
        );

        let default_out = walk_with_theme(&core, default_theme);
        let swapped_out = walk_with_theme(&core, swapped);

        let default_bg = quads(&default_out.scene)[0].fill;
        let swapped_bg = quads(&swapped_out.scene)[0].fill;
        assert_ne!(default_bg, swapped_bg);
        assert_eq!(swapped_bg, swapped.tokens.card_fill);

        let default_text = text_primitives(&default_out.scene)[0].style.color;
        let swapped_text = text_primitives(&swapped_out.scene)[0].style.color;
        assert_ne!(default_text, swapped_text);
        assert_eq!(swapped_text, swapped.tokens.surface_foreground);
    }

    fn y_of(texts: &[&Text], content: &str) -> f32 {
        texts
            .iter()
            .find(|t| t.content == content)
            .unwrap_or_else(|| panic!("no text primitive with content {content:?}"))
            .rect
            .origin
            .y
    }

    /// #192 acceptance criterion #2, exercised through the real `AppTree`
    /// consumer path (not just `bridge.rs`'s isolated-ctx tests). An
    /// overlay badge must be fully transparent to the walker's vertical
    /// flow: not only does `BadgeRenderer::render` skip its own
    /// `cursor_y` advance, [`is_flow_excluded`] also tells
    /// [`walk_children`] to skip the fixed inter-sibling gap it would
    /// otherwise insert *before* the badge — and to not count the badge
    /// toward "first flow child" either, so the sibling after it isn't
    /// gapped twice. With both fixes, a sibling placed after an overlay
    /// badge lands at the *exact same* position as if the badge were
    /// never in the tree at all.
    #[test]
    fn overlay_badge_does_not_disturb_the_next_siblings_position_at_all() {
        let registry = WgpuRendererRegistry::with_defaults();
        let text_system = BitmapTextSystem::new();
        let options = WalkOptions {
            viewport: Size::new(800.0, 600.0),
            theme: WgpuTheme::default(),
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

        let mut tree_without_badge = AppTree::new();
        let root = tree_without_badge.root();
        tree_without_badge
            .push_text(root, "Anchor", TextVariant::Body, "")
            .expect("anchor text");
        tree_without_badge
            .push_text(root, "Sibling", TextVariant::Body, "")
            .expect("sibling text");
        let baseline_out =
            walk_app_tree(&tree_without_badge, &registry, &options).expect("walk baseline");

        let mut tree_with_overlay_badge = AppTree::new();
        let root = tree_with_overlay_badge.root();
        tree_with_overlay_badge
            .push_text(root, "Anchor", TextVariant::Body, "")
            .expect("anchor text");
        // No explicit `x`/`y`: defaults to the walker's current
        // `(content_x, cursor_y)` — the badge sits right where the
        // anchor just finished drawing, the realistic "pin a badge on
        // the icon that was just emitted" shape. A tall `height` would
        // dominate `BadgeRenderer`'s own (already-skipped) cursor
        // advance if that half of the fix ever regressed.
        tree_with_overlay_badge
            .push_custom(
                root,
                "badge",
                serde_json::json!({ "label": "3", "height": 40.0, "overlay": true }),
                "",
            )
            .expect("badge");
        tree_with_overlay_badge
            .push_text(root, "Sibling", TextVariant::Body, "")
            .expect("sibling text");
        let overlay_out =
            walk_app_tree(&tree_with_overlay_badge, &registry, &options).expect("walk overlay");

        let baseline_texts = text_primitives(&baseline_out.scene);
        let overlay_texts = text_primitives(&overlay_out.scene);

        assert_eq!(
            y_of(&baseline_texts, "Anchor"),
            y_of(&overlay_texts, "Anchor"),
            "the anchor paints before the badge either way and must be unaffected"
        );
        assert_eq!(
            y_of(&baseline_texts, "Sibling"),
            y_of(&overlay_texts, "Sibling"),
            "an overlay badge must not shift the next sibling by so much as a pixel, \
             not even by the walker's usual fixed inter-sibling gap"
        );

        let badge_chrome_pos = overlay_out
            .scene
            .primitives
            .iter()
            .position(|p| match p {
                Primitive::Quad(_) => true,
                #[cfg(feature = "slug")]
                Primitive::VectorPath(_) => true,
                _ => false,
            })
            .expect("badge paints chrome");
        let anchor_text_pos = overlay_out
            .scene
            .primitives
            .iter()
            .position(|p| matches!(p, Primitive::Text(t) if t.content == "Anchor"))
            .expect("anchor text");
        assert!(
            anchor_text_pos < badge_chrome_pos,
            "the badge must paint after (on top of) its anchor in paint order"
        );
        assert!(
            overlay_out.hit_tests.is_empty(),
            "plain Text nodes and a Badge atom register no hit entries"
        );
    }

    /// The pre-#192 default (`overlay` absent or `false`) is unchanged:
    /// the badge still advances `cursor_y` past its own rect and still
    /// gets the walker's usual gap before it, same as any other
    /// declarative row.
    #[test]
    fn non_overlay_badge_still_participates_in_normal_flow() {
        let registry = WgpuRendererRegistry::with_defaults();
        let text_system = BitmapTextSystem::new();
        let options = WalkOptions {
            viewport: Size::new(800.0, 600.0),
            theme: WgpuTheme::default(),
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

        let mut tree = AppTree::new();
        let root = tree.root();
        tree.push_text(root, "Anchor", TextVariant::Body, "")
            .expect("anchor text");
        tree.push_custom(
            root,
            "badge",
            serde_json::json!({ "label": "3", "height": 40.0 }),
            "",
        )
        .expect("badge");
        tree.push_text(root, "Sibling", TextVariant::Body, "")
            .expect("sibling text");
        let out = walk_app_tree(&tree, &registry, &options).expect("walk");

        let mut tree_no_badge = AppTree::new();
        let root = tree_no_badge.root();
        tree_no_badge
            .push_text(root, "Anchor", TextVariant::Body, "")
            .expect("anchor text");
        tree_no_badge
            .push_text(root, "Sibling", TextVariant::Body, "")
            .expect("sibling text");
        let baseline = walk_app_tree(&tree_no_badge, &registry, &options).expect("walk baseline");

        let texts = text_primitives(&out.scene);
        let baseline_texts = text_primitives(&baseline.scene);
        assert!(
            y_of(&texts, "Sibling") > y_of(&baseline_texts, "Sibling"),
            "a non-overlay badge must still push the following sibling down"
        );
    }

    /// A `Tooltip` node is always excluded from flow spacing — there is
    /// no non-overlay tooltip (#192). The sibling after one must land
    /// exactly where it would if the tooltip weren't in the tree, the
    /// same contract [`overlay_badge_does_not_disturb_the_next_siblings_position_at_all`]
    /// proves for an overlay badge.
    #[test]
    fn tooltip_node_never_disturbs_the_next_siblings_position() {
        let registry = WgpuRendererRegistry::with_defaults();
        let text_system = BitmapTextSystem::new();
        let options = WalkOptions {
            viewport: Size::new(800.0, 600.0),
            theme: WgpuTheme::default(),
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

        let mut baseline_tree = AppTree::new();
        let root = baseline_tree.root();
        baseline_tree
            .push_text(root, "Anchor", TextVariant::Body, "")
            .expect("anchor text");
        baseline_tree
            .push_text(root, "Sibling", TextVariant::Body, "")
            .expect("sibling text");
        let baseline_out = walk_app_tree(&baseline_tree, &registry, &options).expect("walk");

        let mut tree_with_tooltip = AppTree::new();
        let root = tree_with_tooltip.root();
        tree_with_tooltip
            .push_text(root, "Anchor", TextVariant::Body, "")
            .expect("anchor text");
        tree_with_tooltip
            .push_custom(
                root,
                "tooltip",
                serde_json::json!({
                    "visible": true,
                    "content": "Save",
                    "anchor_width": 40.0,
                    "anchor_height": 20.0,
                }),
                "",
            )
            .expect("tooltip");
        tree_with_tooltip
            .push_text(root, "Sibling", TextVariant::Body, "")
            .expect("sibling text");
        let tooltip_out = walk_app_tree(&tree_with_tooltip, &registry, &options).expect("walk");

        let baseline_texts = text_primitives(&baseline_out.scene);
        let tooltip_texts = text_primitives(&tooltip_out.scene);
        assert_eq!(
            y_of(&baseline_texts, "Sibling"),
            y_of(&tooltip_texts, "Sibling"),
            "a tooltip (always a flow float) must not shift the next sibling at all"
        );
    }

    // ---- per-subtree dirty tracking / WalkCache (#229) ----

    /// A genuinely `'static`, always-empty map for test helpers that
    /// return a `WalkOptions<'a>` with no live scroll state to report
    /// (#328) — a plain `&HashMap::new()` temporary doesn't outlive the
    /// function's own `'a` return lifetime.
    fn empty_scroll_offsets() -> &'static HashMap<NodeId, f32> {
        static EMPTY: std::sync::OnceLock<HashMap<NodeId, f32>> = std::sync::OnceLock::new();
        EMPTY.get_or_init(HashMap::new)
    }

    fn hud_options<'a>(text_system: &'a dyn TextSystem, viewport: Size) -> WalkOptions<'a> {
        WalkOptions {
            viewport,
            theme: WgpuTheme::default(),
            text_system,
            slug_font_id: None,
            slug_font_id_bold: None,
            slug_font_id_medium: None,
            caret_visible: true,
            focus_ring_fade_delta: 1.0,
            scroll_offsets: empty_scroll_offsets(),
            hovered_node: None,
            armed_node: None,
            focused_node: None,
            root_backdrop: None,
            blend_space: BlendSpace::Linear,
        }
    }

    #[cfg(native_shell)]
    #[test]
    fn cached_walk_rechecks_loading_button_animation_slots() {
        use mikui_core::components::{
            ButtonIconPosition, Collapsible, CollapsibleContent, CollapsibleTrigger,
        };

        let mut core = CoreMikui::new()
            .child(Button::new("Sending").loading(ButtonIconPosition::Start))
            .child(Collapsible::composed(
                View::new()
                    .child(CollapsibleTrigger::new(
                        Button::new("Uploading").loading(ButtonIconPosition::End),
                    ))
                    .child(CollapsibleContent::new()),
            ))
            .child(CoreText::new("Before"));
        let tree = core.tree();
        let children = &tree.get(tree.root()).unwrap().children;
        let button = children[0];
        let unrelated = children[2];
        let trigger = tree.nodes().find(|node| {
            matches!(&node.kind, NodeKind::Custom { type_name, .. } if type_name == "disclosure_trigger")
        }).unwrap().id;
        let registry = WgpuRendererRegistry::with_defaults();
        let text = BitmapTextSystem::new();
        let options = hud_options(&text, Size::new(800.0, 600.0));
        let mut cache = WalkCache::new();

        for expected_text in ["Before", "Beyond"] {
            core.tree_mut().set_text(unrelated, expected_text);
            registry.animation_slots.replace(Some(Vec::new()));
            let (output, _) =
                walk_app_tree_cached(core.tree(), &registry, &options, &mut cache).unwrap();
            let slots = registry.animation_slots.take().unwrap();
            assert_eq!(
                slots.len(),
                2,
                "each loading button registers its spinner on every walk"
            );
            for (id, (index, _)) in [button, trigger].into_iter().zip(slots) {
                let bounds = output
                    .layouts
                    .iter()
                    .find(|layout| layout.node == id)
                    .unwrap()
                    .rect;
                let Primitive::PushTransform(transform) = output.scene.primitives[index] else {
                    panic!("spinner slot must address a transform in the current scene");
                };
                assert!(crate::types::rect_contains(bounds, transform.pivot));
            }
        }
    }

    #[test]
    fn cached_walk_rechecks_field_checkbox_label_hit_after_control_changes() {
        use mikui_core::components::{field::field_part, Checkbox, Field};
        use mikui_runtime::FieldSlot;

        let mut core = CoreMikui::new()
            .child(Field::new("Notify", Checkbox::new().disabled(true)).checkbox_card());
        let tree = core.tree();
        let field = tree.get(tree.root()).unwrap().children[0];
        let caption = field_part(tree, field, FieldSlot::Label).unwrap();
        let checkbox = field_part(tree, field, FieldSlot::Control).unwrap();
        let node = tree.get(checkbox).unwrap();
        let parent = node.parent.unwrap();
        let class = node.class.raw().to_owned();
        let NodeKind::Custom { props, .. } = &node.kind else {
            panic!("expected checkbox")
        };
        let mut props = props.clone();
        let registry = WgpuRendererRegistry::with_defaults();
        let text = BitmapTextSystem::new();
        let options = hud_options(&text, Size::new(800.0, 600.0));
        let mut cache = WalkCache::new();
        let mut hit_label = |tree: &AppTree| {
            let (output, _) = walk_app_tree_cached(tree, &registry, &options, &mut cache).unwrap();
            let rect = output
                .layouts
                .iter()
                .find(|layout| layout.node == caption)
                .unwrap()
                .rect;
            let hit = crate::pointer::hit_entry(&output.hit_tests, rect.center())?;
            Some((hit.node, hit.disabled))
        };

        assert_eq!(hit_label(core.tree()), Some((checkbox, true)));
        let label_revision = core.tree().subtree_revision(caption);
        props["disabled"] = false.into();
        assert!(core.tree_mut().set_custom_props(checkbox, &props));
        assert_eq!(core.tree().subtree_revision(caption), label_revision);
        assert_eq!(hit_label(core.tree()), Some((checkbox, false)));

        let tree = core.tree_mut();
        tree.remove_node(checkbox);
        assert_eq!(hit_label(tree), None);
        let replacement = tree.push_custom(parent, "checkbox", props, &class).unwrap();
        tree.set_field_slot(replacement, FieldSlot::Control);
        assert_eq!(tree.subtree_revision(caption), label_revision);
        assert_eq!(hit_label(tree), Some((replacement, false)));
    }

    /// A hover change evicts only what it can repaint: with no `mark_dirty`,
    /// the siblings are reused and the result equals a fresh walk.
    #[test]
    fn cached_walk_rewalks_only_the_hovered_branches_on_a_hover_change() {
        use mikui_style::element::{HoverForeground, Paint};

        let mut tree = AppTree::new();
        let root = tree.root();
        let hover = "hover:bg-card hover:text-foreground";
        let first = tree
            .push_button(root, "One", ButtonVariant::Primary, hover, None)
            .unwrap();
        let second = tree
            .push_button(root, "Two", ButtonVariant::Primary, hover, None)
            .unwrap();
        tree.push_text(root, "Still", TextVariant::Body, "")
            .unwrap();
        // A control three levels down whose text takes its hover color.
        let outer = tree.push_view(root, "").unwrap();
        let middle = tree.push_view(outer, "").unwrap();
        let nested = tree.push_view(middle, "").unwrap();
        tree.set_presentation(nested, HoverForeground(Paint::Destructive));
        tree.push_text(nested, "Deep", TextVariant::Body, "")
            .unwrap();
        tree.push_text(middle, "Beside", TextVariant::Body, "")
            .unwrap();

        let registry = WgpuRendererRegistry::with_defaults();
        let text_system = BitmapTextSystem::new();
        let mut options = hud_options(&text_system, Size::new(800.0, 600.0));
        let mut cache = WalkCache::new();
        let (idle, _) =
            walk_app_tree_cached(&tree, &registry, &options, &mut cache).expect("first walk");

        for (hovered, step, reused) in [
            (Some(first), "enter", 3),
            (Some(second), "move between controls", 2),
            (Some(nested), "enter the nested control", 3),
            (None, "leave", 3),
        ] {
            options.hovered_node = hovered;
            let (cached, stats) =
                walk_app_tree_cached(&tree, &registry, &options, &mut cache).expect("cached walk");
            let fresh = walk_app_tree(&tree, &registry, &options).expect("fresh walk");
            assert_eq!(cached.scene.primitives, fresh.scene.primitives, "{step}");
            assert_eq!(
                format!("{:?}{:?}", cached.hit_tests, cached.layouts),
                format!("{:?}{:?}", fresh.hit_tests, fresh.layouts),
                "{step}"
            );
            assert!(
                stats.reused >= reused,
                "{step}: the untouched siblings must be reused: {stats:?}"
            );
            assert_eq!(
                cached.scene.primitives == idle.scene.primitives,
                hovered.is_none(),
                "{step}"
            );
        }
    }

    /// Acceptance #3: editing one leaf's text must not force a full-tree
    /// walk — every unrelated row must be spliced from the cache instead of
    /// re-walked, and the fast path must still reproduce exactly what a
    /// fresh, uncached walk would have produced (acceptance #2).
    #[test]
    fn cached_walk_reuses_unchanged_sibling_subtrees_after_a_single_text_edit() {
        const ROWS: usize = 50;
        let mut tree = AppTree::new();
        let root = tree.root();
        let mut texts = Vec::with_capacity(ROWS);
        for i in 0..ROWS {
            let row = tree.push_view(root, "").unwrap();
            let text = tree
                .push_text(row, format!("row {i}"), TextVariant::Body, "")
                .unwrap();
            texts.push(text);
        }

        let registry = WgpuRendererRegistry::with_defaults();
        let text_system = BitmapTextSystem::new();
        let options = hud_options(&text_system, Size::new(800.0, 4000.0));
        let mut cache = WalkCache::new();

        let (_first_out, first_stats) =
            walk_app_tree_cached(&tree, &registry, &options, &mut cache).expect("first walk");
        assert_eq!(
            first_stats.reused, 0,
            "nothing is cached yet; the first walk must report zero reuse"
        );
        assert_eq!(
            first_stats.walked as usize,
            ROWS * 2,
            "the first walk must walk every row's View and its Text child once each"
        );

        // Same font/width — still a single line, so this does not change
        // row 0's height and must not shift any later sibling.
        assert!(tree.set_text(texts[0], "row 0 (updated)"));

        let (incremental_out, second_stats) =
            walk_app_tree_cached(&tree, &registry, &options, &mut cache).expect("second walk");

        assert_eq!(
            second_stats.walked, 2,
            "only the dirty row's View and its Text child should be re-walked, got {second_stats:?}"
        );
        assert_eq!(
            second_stats.reused,
            (ROWS - 1) as u32,
            "every other row's View subtree must be spliced from the cache"
        );

        let fresh = walk_app_tree(&tree, &registry, &options).expect("fresh reference walk");
        assert_eq!(
            incremental_out, fresh,
            "the incrementally-rebuilt output must exactly match a fresh, uncached walk"
        );
    }

    /// #298: a removed node's `WalkCache` entry must not sit there forever.
    /// `AppTree::remove_node` bumps the freed slot's generation, so the
    /// exact `(index, generation)` key its entry was captured under can
    /// never be looked up again — nothing short of `WalkCache::prune_removed`
    /// (wired into every `walk_app_tree_cached` call) would ever reclaim it.
    /// Drives many remove+add cycles on the same subtree position and
    /// asserts `entries` stays bounded instead of growing with the cycle
    /// count, per the issue's acceptance criteria.
    #[test]
    fn walk_cache_entries_stay_bounded_across_repeated_remove_add_cycles() {
        const CYCLES: usize = 200;
        let mut tree = AppTree::new();
        let root = tree.root();

        let registry = WgpuRendererRegistry::with_defaults();
        let text_system = BitmapTextSystem::new();
        let options = hud_options(&text_system, Size::new(800.0, 600.0));
        let mut cache = WalkCache::new();

        for i in 0..CYCLES {
            let row = tree.push_view(root, "").unwrap();
            tree.push_text(row, format!("row {i}"), TextVariant::Body, "")
                .unwrap();
            walk_app_tree_cached(&tree, &registry, &options, &mut cache).expect("walk after add");
            tree.remove_node(row);
        }
        // One more walk so this cycle's own removal (nothing else triggers
        // a prune after the loop's last `remove_node`) gets swept too.
        walk_app_tree_cached(&tree, &registry, &options, &mut cache)
            .expect("walk after final removal");

        assert!(
            cache.entries.len() < CYCLES / 2,
            "WalkCache::entries must stay bounded across repeated remove+add \
             cycles instead of growing with the cycle count; got {} entries \
             after {CYCLES} cycles",
            cache.entries.len()
        );
    }

    /// A clean subtree is only safe to reuse at its *exact* previous
    /// position. When an earlier sibling's height changes (wraps onto an
    /// extra line here), every later sibling must miss and re-walk rather
    /// than reuse a now-wrong cached position — and the result must still
    /// match a fresh walk exactly.
    #[test]
    fn cached_walk_rewalks_later_siblings_when_an_earlier_one_changes_height() {
        let mut tree = AppTree::new();
        let root = tree.root();
        let heading = tree.push_text(root, "hi", TextVariant::Body, "").unwrap();
        let after = tree
            .push_text(root, "after", TextVariant::Body, "")
            .unwrap();

        let registry = WgpuRendererRegistry::with_defaults();
        let text_system = BitmapTextSystem::new();
        // Narrow enough that a long string wraps onto a second line.
        let options = hud_options(&text_system, Size::new(140.0, 400.0));
        let mut cache = WalkCache::new();

        walk_app_tree_cached(&tree, &registry, &options, &mut cache).expect("first walk");

        assert!(tree.set_text(
            heading,
            "a heading long enough to wrap onto a second line at this width"
        ));

        let (out, stats) =
            walk_app_tree_cached(&tree, &registry, &options, &mut cache).expect("second walk");
        assert_eq!(
            stats.reused, 0,
            "the wrapped heading shifted every sibling's position, so none can be reused: {stats:?}"
        );

        let fresh = walk_app_tree(&tree, &registry, &options).expect("fresh reference walk");
        assert_eq!(out, fresh);
        let _ = after;
    }

    /// #287: the redesigned [`CacheKey`] keys on the node's own computed
    /// rect rather than the pre-#287 `content_x`/`cursor_y`/`content_width`
    /// triple. A second walk of a genuinely *unchanged* tree — no mutation,
    /// no `mark_dirty`, same viewport/theme — must therefore hit on every
    /// single subtree: nothing re-walks at all.
    #[test]
    fn cached_walk_of_a_truly_unchanged_tree_reuses_every_subtree() {
        const ROWS: usize = 5;
        let mut tree = AppTree::new();
        let root = tree.root();
        for i in 0..ROWS {
            tree.push_text(root, format!("row {i}"), TextVariant::Body, "")
                .unwrap();
        }

        let registry = WgpuRendererRegistry::with_defaults();
        let text_system = BitmapTextSystem::new();
        let options = hud_options(&text_system, Size::new(800.0, 600.0));
        let mut cache = WalkCache::new();

        walk_app_tree_cached(&tree, &registry, &options, &mut cache).expect("first walk");
        let (out, stats) =
            walk_app_tree_cached(&tree, &registry, &options, &mut cache).expect("second walk");

        assert_eq!(
            stats.walked, 0,
            "an unchanged tree must re-walk nothing: {stats:?}"
        );
        assert_eq!(
            stats.reused, ROWS as u32,
            "every row must be served from the cache: {stats:?}"
        );

        let fresh = walk_app_tree(&tree, &registry, &options).expect("fresh reference walk");
        assert_eq!(out, fresh);
    }

    /// The coarse [`AppTree::mark_dirty`] escape hatch (what an action
    /// closure calls after mutating state the tracked setters never see)
    /// must flush the *entire* cache, not just whatever subtree happens to
    /// look dirty — `subtree_revision` cannot see that kind of change at
    /// all.
    #[test]
    fn mark_dirty_flushes_the_whole_cache_even_with_no_tracked_mutation() {
        let mut tree = AppTree::new();
        let root = tree.root();
        for i in 0..5 {
            tree.push_text(root, format!("row {i}"), TextVariant::Body, "")
                .unwrap();
        }

        let registry = WgpuRendererRegistry::with_defaults();
        let text_system = BitmapTextSystem::new();
        let options = hud_options(&text_system, Size::new(800.0, 600.0));
        let mut cache = WalkCache::new();
        walk_app_tree_cached(&tree, &registry, &options, &mut cache).expect("first walk");

        tree.mark_dirty();

        let (_out, stats) =
            walk_app_tree_cached(&tree, &registry, &options, &mut cache).expect("second walk");
        assert_eq!(
            stats.reused, 0,
            "mark_dirty's epoch bump must invalidate every cached subtree: {stats:?}"
        );
    }

    /// A theme swap repaints every themed color without touching the tree
    /// at all — `subtree_revision` never moves, so the cache must be
    /// flushed on the theme (and viewport) comparison instead.
    #[test]
    fn theme_change_flushes_the_whole_cache_and_output_matches_a_fresh_walk() {
        let mut tree = AppTree::new();
        let root = tree.root();
        tree.push_text(root, "hello", TextVariant::Body, "")
            .unwrap();

        let registry = WgpuRendererRegistry::with_defaults();
        let text_system = BitmapTextSystem::new();
        let viewport = Size::new(800.0, 600.0);
        let mut cache = WalkCache::new();

        let options_a = hud_options(&text_system, viewport);
        walk_app_tree_cached(&tree, &registry, &options_a, &mut cache).expect("first walk");

        let mut theme_b = WgpuTheme::default();
        theme_b.tokens.surface_foreground = Color {
            r: 0.1,
            g: 0.2,
            b: 0.3,
            a: 1.0,
        };
        let options_b = WalkOptions {
            viewport,
            theme: theme_b,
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

        let (out, stats) =
            walk_app_tree_cached(&tree, &registry, &options_b, &mut cache).expect("second walk");
        assert_eq!(
            stats.reused, 0,
            "a theme change must invalidate every cached subtree: {stats:?}"
        );

        let fresh = walk_app_tree(&tree, &registry, &options_b).expect("fresh reference walk");
        assert_eq!(out, fresh);
    }

    /// A `Custom` node's subtree must never be served from the cache: its
    /// output can depend on state outside the tree entirely, which
    /// `subtree_revision` cannot see.
    #[test]
    fn a_subtree_containing_a_custom_node_is_never_cached() {
        let mut tree = AppTree::new();
        let root = tree.root();
        let row = tree.push_view(root, "").unwrap();
        tree.push_custom(row, "tooltip", serde_json::json!({}), "")
            .unwrap();

        let registry = WgpuRendererRegistry::with_defaults();
        let text_system = BitmapTextSystem::new();
        let options = hud_options(&text_system, Size::new(800.0, 600.0));
        let mut cache = WalkCache::new();

        walk_app_tree_cached(&tree, &registry, &options, &mut cache).expect("first walk");
        let (_out, stats) =
            walk_app_tree_cached(&tree, &registry, &options, &mut cache).expect("second walk");
        assert_eq!(
            stats.reused, 0,
            "a subtree containing a Custom node must always re-walk: {stats:?}"
        );
    }

    /// #268: `AppTree::reorder_children` only touches the parent, not the
    /// moved children themselves, so a naive cache keyed on
    /// `subtree_revision` alone could splice a moved child's *old*
    /// cached primitives back in at its *new* position. The redesigned
    /// [`CacheKey`] also carries the node's own computed `rect`, which
    /// changes when a reorder shifts a node's position — guarding exactly
    /// this case. Prove it: a cached walk after a reorder must match a
    /// fresh, uncached walk of the same (reordered) tree exactly.
    #[test]
    fn cached_walk_after_a_reorder_matches_a_fresh_walk() {
        let mut tree = AppTree::new();
        let root = tree.root();
        let a = tree
            .push_text(root, "row a", TextVariant::Body, "")
            .unwrap();
        let b = tree
            .push_text(root, "row b", TextVariant::Body, "")
            .unwrap();
        let c = tree
            .push_text(root, "row c", TextVariant::Body, "")
            .unwrap();

        let registry = WgpuRendererRegistry::with_defaults();
        let text_system = BitmapTextSystem::new();
        let options = hud_options(&text_system, Size::new(800.0, 600.0));
        let mut cache = WalkCache::new();

        walk_app_tree_cached(&tree, &registry, &options, &mut cache).expect("first walk");

        assert!(tree.reorder_children(root, &[c, a, b]));

        let (incremental_out, _stats) =
            walk_app_tree_cached(&tree, &registry, &options, &mut cache).expect("second walk");
        let fresh = walk_app_tree(&tree, &registry, &options).expect("fresh reference walk");

        assert_eq!(
            incremental_out, fresh,
            "a cached walk after reordering children must exactly match an uncached walk — \
             never serve a moved child's primitives at its old position"
        );
    }

    /// Complements the correctness proof above with an efficiency proof:
    /// a reorder that only actually moves *some* children must still
    /// serve the untouched ones from the cache. All three rows above
    /// change rect (full shuffle), so that test alone can't distinguish
    /// "the cache is doing its job" from "the cache safety net just
    /// happens to miss on everything, correctly but uselessly."
    #[test]
    fn cached_walk_after_a_partial_reorder_reuses_the_rows_that_did_not_move() {
        let mut tree = AppTree::new();
        let root = tree.root();
        let a = tree
            .push_text(root, "row a", TextVariant::Body, "")
            .unwrap();
        let b = tree
            .push_text(root, "row b", TextVariant::Body, "")
            .unwrap();
        let c = tree
            .push_text(root, "row c", TextVariant::Body, "")
            .unwrap();
        let d = tree
            .push_text(root, "row d", TextVariant::Body, "")
            .unwrap();

        let registry = WgpuRendererRegistry::with_defaults();
        let text_system = BitmapTextSystem::new();
        let options = hud_options(&text_system, Size::new(800.0, 600.0));
        let mut cache = WalkCache::new();

        walk_app_tree_cached(&tree, &registry, &options, &mut cache).expect("first walk");

        // Only swap the last two rows — "row a" and "row b" keep their
        // exact previous rect.
        assert!(tree.reorder_children(root, &[a, b, d, c]));

        let (incremental_out, stats) =
            walk_app_tree_cached(&tree, &registry, &options, &mut cache).expect("second walk");

        assert_eq!(
            stats.reused, 2,
            "the two rows that did not move must be served from the cache: {stats:?}"
        );
        assert_eq!(
            stats.walked, 2,
            "only the two swapped rows should re-walk: {stats:?}"
        );

        let fresh = walk_app_tree(&tree, &registry, &options).expect("fresh reference walk");
        assert_eq!(incremental_out, fresh);
    }

    /// Same hazard as above, but for [`AppTree::set_class`]: changing a
    /// sibling's class (and therefore its size) must not leave a later
    /// sibling's cached-but-now-wrong position in the output.
    #[test]
    fn cached_walk_after_set_class_resizes_a_sibling_matches_a_fresh_walk() {
        let mut tree = AppTree::new();
        let root = tree.root();
        let resized = tree.push_view(root, "").unwrap();
        tree.push_text(resized, "hi", TextVariant::Body, "")
            .unwrap();
        tree.push_text(root, "after", TextVariant::Body, "")
            .unwrap();

        let registry = WgpuRendererRegistry::with_defaults();
        let text_system = BitmapTextSystem::new();
        let options = hud_options(&text_system, Size::new(800.0, 600.0));
        let mut cache = WalkCache::new();

        let (first_out, _first_stats) =
            walk_app_tree_cached(&tree, &registry, &options, &mut cache).expect("first walk");
        let first_y = y_of(&text_primitives(&first_out.scene), "after");

        assert!(tree.set_class(resized, "p-4").unwrap());

        let (incremental_out, _stats) =
            walk_app_tree_cached(&tree, &registry, &options, &mut cache).expect("second walk");
        let fresh = walk_app_tree(&tree, &registry, &options).expect("fresh reference walk");

        assert_eq!(
            incremental_out, fresh,
            "a cached walk after a sibling's class/size change must exactly match an \
             uncached walk"
        );
        // Positive control: `p-4` must have actually grown `resized`'s
        // box and shifted "after" down — otherwise the equality assertion
        // above would trivially pass even if `set_class` silently did
        // nothing at all.
        let second_y = y_of(&text_primitives(&incremental_out.scene), "after");
        assert!(
            second_y > first_y,
            "set_class(\"p-4\") must grow the sibling's box and push \"after\" down: \
             before={first_y}, after={second_y}"
        );
    }

    // ---- #267: per-node transform ----

    /// Index of the first/last `Transform` marker in `primitives`, if any.
    fn transform_marker_bounds(primitives: &[Primitive]) -> Option<(usize, usize)> {
        let first = primitives
            .iter()
            .position(|p| matches!(p, Primitive::PushTransform(_)))?;
        let last = primitives
            .iter()
            .position(|p| matches!(p, Primitive::PopTransform))?;
        Some((first, last))
    }

    #[test]
    fn paint_motion_moves_scroll_clips_with_their_hit_targets() {
        use mikui_style::element::PaintMotion;
        let mut core = CoreMikui::new().child(
            View::new().child(
                ScrollArea::new()
                    .class("w-24 h-16")
                    .child(Button::new("Press").on_press(|| {})),
            ),
        );
        let root = core.tree().root();
        let parent = core.tree().get(root).unwrap().children[0];
        let area = core.tree().get(parent).unwrap().children[0];
        let before = walk_with_scroll_offsets(&core, &HashMap::new());
        for (id, x, y) in [(parent, 20., 4.), (area, 100., 8.)] {
            core.tree_mut().set_presentation(
                id,
                PaintMotion {
                    x,
                    y,
                    ..Default::default()
                },
            );
        }
        let after = walk_with_scroll_offsets(&core, &HashMap::new());
        let mut expected = before.scroll_viewports[&area].rect;
        expected.origin.x += 120.;
        expected.origin.y += 12.;
        assert_eq!(after.scroll_viewports[&area].rect, expected);
        assert!(after.hit_tests.iter().any(|hit| {
            hit.clip_rect == Some(expected) && hit.rect.origin.x >= expected.origin.x
        }));
    }

    #[test]
    fn paint_motion_moves_descendants_and_keeps_adjacent_layout_stable() {
        use mikui_style::element::PaintMotion;
        let mut tree = AppTree::new();
        let root = tree.root();
        let view = tree.push_view(root, "flex flex-col").unwrap();
        let child = tree
            .push_button(view, "Press", ButtonVariant::Primary, "", None)
            .unwrap();
        let next = tree.push_view(root, "bg-card h-6").unwrap();
        let registry = WgpuRendererRegistry::with_defaults();
        let system = BitmapTextSystem::new();
        let options = hud_options(&system, Size::new(480., 320.));
        let walk = |tree: &AppTree| walk_app_tree(tree, &registry, &options).unwrap();
        let rect = |out: &WalkOutput, id| out.layouts.iter().find(|l| l.node == id).unwrap().rect;
        let before = walk(&tree);
        tree.set_presentation(
            view,
            PaintMotion {
                x: 18.,
                y: 6.,
                scale: 0.94,
                opacity: 0.35,
                origin: [1.; 2],
                blur: 0.,
            },
        );
        let after = walk(&tree);
        assert_eq!(rect(&after, next), rect(&before, next));
        for id in [view, child] {
            assert_eq!(rect(&after, id).origin.x, rect(&before, id).origin.x + 18.);
            assert_eq!(rect(&after, id).origin.y, rect(&before, id).origin.y + 6.);
        }
        let (start, _) = transform_marker_bounds(&after.scene.primitives).unwrap();
        let Primitive::PushTransform(transform) = after.scene.primitives[start] else {
            unreachable!()
        };
        assert_eq!(transform.opacity, 0.35);
        assert_eq!(transform.scale, 0.94);
        let bounds = rect(&after, view);
        assert_eq!(transform.pivot.x, bounds.origin.x + bounds.size.width);
        assert_eq!(transform.pivot.y, bounds.origin.y + bounds.size.height);
    }

    #[test]
    fn identity_transform_emits_no_markers_at_all() {
        let mut tree = AppTree::new();
        let root = tree.root();
        tree.push_view(root, "bg-card").unwrap();

        let registry = WgpuRendererRegistry::with_defaults();
        let text_system = BitmapTextSystem::new();
        let options = hud_options(&text_system, Size::new(800.0, 600.0));
        let out = walk_app_tree(&tree, &registry, &options).expect("walk");
        assert!(
            transform_marker_bounds(&out.scene.primitives).is_none(),
            "a node with the default (identity) transform must emit no \
             PushTransform/PopTransform at all"
        );
    }

    #[test]
    fn set_rotation_brackets_the_nodes_own_primitives_with_push_pop_transform() {
        let mut tree = AppTree::new();
        let root = tree.root();
        let view = tree.push_view(root, "bg-card").unwrap();
        assert!(tree.set_rotation(view, 0.5));

        let registry = WgpuRendererRegistry::with_defaults();
        let text_system = BitmapTextSystem::new();
        let options = hud_options(&text_system, Size::new(800.0, 600.0));
        let out = walk_app_tree(&tree, &registry, &options).expect("walk");

        let (first, last) = transform_marker_bounds(&out.scene.primitives)
            .expect("a rotated node must emit a PushTransform/PopTransform pair");
        assert!(
            first < last,
            "PushTransform must precede its matching PopTransform"
        );

        let Primitive::PushTransform(local) = &out.scene.primitives[first] else {
            unreachable!("transform_marker_bounds already located a PushTransform here");
        };
        assert_eq!(local.rotation, 0.5);
        assert_eq!(local.scale, 1.0);
        assert_eq!(local.opacity, 1.0);

        // The view's own Quad must land strictly between the two markers.
        let quad_index = out
            .scene
            .primitives
            .iter()
            .position(|p| matches!(p, Primitive::Quad(_)))
            .expect("bg-card view must paint a Quad");
        assert!(
            first < quad_index && quad_index < last,
            "the rotated node's own Quad must be bracketed by its PushTransform/PopTransform"
        );
    }

    #[test]
    fn a_rotated_containers_child_primitives_land_inside_its_transform_scope() {
        // Cascading (#267): wrapping the *entire* dispatch (container +
        // recursive child walk) in one Push/Pop pair is what makes a
        // child's geometry inherit its ancestor's transform, composed at
        // consumption time by `render::apply_transform_primitive` — this
        // test pins the *primitive-stream* half of that (the child's own
        // primitives sit inside the parent's bracket); `render/mod.rs`'s
        // own `gui_vertices` tests already pin the actual pixel math.
        let mut tree = AppTree::new();
        let root = tree.root();
        let container = tree.push_view(root, "").unwrap();
        tree.push_button(container, "Save", ButtonVariant::Primary, "", None)
            .unwrap();
        assert!(tree.set_rotation(container, 0.25));

        let registry = WgpuRendererRegistry::with_defaults();
        let text_system = BitmapTextSystem::new();
        let options = hud_options(&text_system, Size::new(800.0, 600.0));
        let out = walk_app_tree(&tree, &registry, &options).expect("walk");

        let (first, last) = transform_marker_bounds(&out.scene.primitives)
            .expect("the rotated container must emit a PushTransform/PopTransform pair");
        let button_quad_index = out
            .scene
            .primitives
            .iter()
            .position(|p| matches!(p, Primitive::Quad(_)))
            .expect("the button must paint a Quad");
        assert!(
            first < button_quad_index && button_quad_index < last,
            "the child button's Quad must land inside its rotated ancestor's transform scope"
        );
    }

    #[test]
    fn cached_walk_matches_fresh_walk_after_a_siblings_rotation_change() {
        // Mirrors `cached_walk_reuses_unchanged_sibling_subtrees_after_a_
        // single_text_edit` above, for a rotation change instead of a
        // text/class change: `set_rotation` calls `touch`, which already
        // invalidates `subtree_revision` the same way every other setter
        // does, so `WalkCache` needs no #267-specific change at all — this
        // is the regression test for that claim, not just a design note.
        //
        // Walk 1 is cold (nothing cached yet). Walk 2 follows the rotation
        // change itself, so `rotated`'s own `subtree_revision` moved and it
        // is *re-walked*, not spliced — that walk alone cannot prove the
        // cache-hit path is correct for a rotated node, only that a
        // *re-walk* produces the right markers (already covered by
        // `set_rotation_brackets_the_nodes_own_primitives_with_push_pop_
        // transform` above). Walk 3 changes nothing at all, so `rotated`'s
        // *own* now-stable entry — markers included — is what gets spliced
        // back; `WalkStats::reused` pins that this is a real cache hit, not
        // a re-walk that happens to produce the same output.
        let mut tree = AppTree::new();
        let root = tree.root();
        let rotated = tree.push_view(root, "bg-card").unwrap();
        tree.push_view(root, "bg-card").unwrap();

        let registry = WgpuRendererRegistry::with_defaults();
        let text_system = BitmapTextSystem::new();
        let options = hud_options(&text_system, Size::new(800.0, 600.0));
        let mut cache = WalkCache::new();

        let (_first_out, _first_stats) =
            walk_app_tree_cached(&tree, &registry, &options, &mut cache).expect("first walk");

        assert!(tree.set_rotation(rotated, 0.75));

        let (_incremental_out, _stats) =
            walk_app_tree_cached(&tree, &registry, &options, &mut cache).expect("second walk");

        let (stable_out, stable_stats) =
            walk_app_tree_cached(&tree, &registry, &options, &mut cache).expect("third walk");
        let fresh = walk_app_tree(&tree, &registry, &options).expect("fresh reference walk");

        assert_eq!(
            stable_out, fresh,
            "a cached walk, once the tree is stable again after a rotation change, must \
             exactly match an uncached walk"
        );
        assert_eq!(
            stable_stats.reused, 2,
            "both the rotated node's own (now-stable) entry and its unrelated sibling's \
             entry must be real cache hits on this third, change-free walk — not just a \
             re-walk that happens to agree with a fresh one"
        );
        assert_eq!(stable_stats.walked, 0);
        // Positive control: the rotation change must have actually
        // produced a transform marker that survived the cache-hit splice —
        // otherwise the equality assertion above would trivially pass even
        // if `set_rotation` silently did nothing, or if the splice dropped
        // the markers.
        assert!(transform_marker_bounds(&stable_out.scene.primitives).is_some());
    }

    // #267 review follow-up: the root node's own `transform` field was
    // accepted by `set_rotation`/`set_scale`/`set_opacity` (they operate on
    // any `NodeId`, root included — `AppTree::set_opacity`'s own doc has no
    // root special-case) but never actually rendered — traversal started at
    // `root.children` directly, bypassing the push/pop bracket `walk_node`
    // applies to every other node. These tests pin the fix: the walker now
    // brackets `walk_children(&root.children, ...)` itself, reading
    // `root.transform` the same way `walk_node` reads any other node's.

    #[test]
    fn root_opacity_brackets_the_entire_walk_in_push_pop_transform() {
        let mut tree = AppTree::new();
        let root = tree.root();
        assert!(tree.set_opacity(root, 0.0));
        tree.push_view(root, "bg-card").unwrap();

        let registry = WgpuRendererRegistry::with_defaults();
        let text_system = BitmapTextSystem::new();
        let options = hud_options(&text_system, Size::new(800.0, 600.0));
        let out = walk_app_tree(&tree, &registry, &options).expect("walk");

        let (first, last) = transform_marker_bounds(&out.scene.primitives)
            .expect("a zero-opacity root must emit a PushTransform/PopTransform pair");
        assert_eq!(first, 0, "the root's own bracket must wrap the *entire* walk, so its PushTransform is the very first primitive");
        assert_eq!(
            last,
            out.scene.primitives.len() - 1,
            "the root's own PopTransform must be the very last primitive"
        );

        let Primitive::PushTransform(local) = &out.scene.primitives[first] else {
            unreachable!("transform_marker_bounds already located a PushTransform here");
        };
        assert_eq!(local.opacity, 0.0);
        assert_eq!(local.rotation, 0.0);
        assert_eq!(local.scale, 1.0);
        assert_eq!(
            local.pivot,
            Rect::new(Point::new(0.0, 0.0), options.viewport).center(),
            "the root has no laid-out rect of its own (`mikui_layout::compute_layout`'s \
             `flatten` never assigns it one) — its pivot must fall back to the viewport's \
             own center, matching a CSS `transform` with no explicit `transform-origin`"
        );
    }

    #[test]
    fn root_scale_zero_collapses_every_triangle_through_the_public_tessellator() {
        // End-to-end repro of the review's own literal example — chains
        // this fix with the public-tessellator fix
        // (`tessellation::tests::transform_scope_at_scale_zero_collapses_
        // every_point_to_the_pivot`): `set_scale(tree.root(), 0.0)` must
        // make every triangle this tree ever paints collapse to the
        // viewport's own pivot once walked and tessellated, through the
        // exact same public API (`tessellate_scene`) a host would call.
        let mut tree = AppTree::new();
        let root = tree.root();
        assert!(tree.set_scale(root, 0.0));
        let view = tree.push_view(root, "bg-card").unwrap();
        tree.push_button(view, "Save", ButtonVariant::Primary, "", None)
            .unwrap();

        let registry = WgpuRendererRegistry::with_defaults();
        let text_system = BitmapTextSystem::new();
        let viewport = Size::new(800.0, 600.0);
        let options = hud_options(&text_system, viewport);
        let out = walk_app_tree(&tree, &registry, &options).expect("walk");

        let triangles = crate::tessellation::tessellate_scene(&out.scene);
        assert!(
            !triangles.is_empty(),
            "a bg-card view + button must still paint real geometry under scale 0.0"
        );
        let pivot = Rect::new(Point::new(0.0, 0.0), viewport).center();
        for t in &triangles {
            for p in t.points {
                assert_eq!(
                    (p.x, p.y),
                    (pivot.x, pivot.y),
                    "every triangle in the whole tree must collapse to the viewport's \
                     pivot under a zero-scale root transform"
                );
            }
        }
    }

    #[test]
    fn toggling_root_opacity_is_reflected_on_the_very_next_cached_walk() {
        // The root's own bracket (above) sits *outside* `walk_children`'s
        // cache-splice mechanism entirely — it reads `root.transform`
        // fresh on every call to `walk_app_tree_cached`, never through a
        // per-node `WalkCache` entry (those are keyed by child `NodeId`,
        // never the root). So unlike a *child's* rotation/scale/opacity
        // change (which only takes effect once that child's own
        // `subtree_revision` invalidates its cache entry), a root-only
        // change must be visible on the very next walk — cached or not —
        // even if every child's own entry is still a clean cache hit.
        let mut tree = AppTree::new();
        let root = tree.root();
        tree.push_view(root, "bg-card").unwrap();

        let registry = WgpuRendererRegistry::with_defaults();
        let text_system = BitmapTextSystem::new();
        let options = hud_options(&text_system, Size::new(800.0, 600.0));
        let mut cache = WalkCache::new();

        let (first_out, first_stats) =
            walk_app_tree_cached(&tree, &registry, &options, &mut cache).expect("first walk");
        assert!(transform_marker_bounds(&first_out.scene.primitives).is_none());

        assert!(tree.set_opacity(root, 0.25));
        let (second_out, second_stats) =
            walk_app_tree_cached(&tree, &registry, &options, &mut cache).expect("second walk");

        assert!(
            transform_marker_bounds(&second_out.scene.primitives).is_some(),
            "the opacity change on the root must be reflected on the very next walk"
        );
        assert_eq!(
            second_stats.reused, first_stats.walked,
            "the child view's own cache entry (unaffected by a root-only change) must \
             still be a real cache hit — the root's own bracket is not part of that \
             entry at all"
        );
        assert_eq!(
            second_stats.walked, 0,
            "no node needed a real re-walk — only the root's own, cache-exempt bracket \
             changed"
        );
    }

    /// #533 review's own worked example: "a 50%-opaque white card over white
    /// and the default shadows" and a disabled, opaque-black descendant.
    /// Ignoring `card_elevated()`'s shadow entirely gives 0.5. The review's
    /// figure, 0.4709, held while the Card's shadow tokens painted at `0.6`
    /// of their alpha (the painter's blur-opacity factor, which this fold
    /// mirrors, see [`card_ambient_background`]'s own doc). #1270 changed the
    /// Card so that the token pre-divides by that factor: each layer now
    /// paints the CSS `0.1`, the fold is `0.5 + 0.5 * 0.9 * 0.9`, and the
    /// resolved figure is 0.4525. The `0.6` scaling itself is guarded by the
    /// sibling test below, on synthetic round-number layers that do not
    /// depend on any theme token.
    #[test]
    fn card_ambient_background_matches_the_533_review_worked_example_exactly() {
        let mut theme = WgpuTheme::default();
        // The review's own synthetic scenario: a 50%-opaque white card
        // fill — not necessarily this theme's real (opaque) `card_fill`
        // token — over a white page. Leaves `card_shadow` at the theme's
        // real default tokens (two black layers, 0.1 alpha each — see
        // `card_shadow_tokens`), the "default shadows" the review's own
        // text names.
        theme.tokens.card_fill = Color::rgba(1.0, 1.0, 1.0, 0.5);
        let white_page = Color::rgba(1.0, 1.0, 1.0, 1.0);

        let ambient = card_ambient_background(
            theme.tokens.card_fill,
            theme.card_elevated().shadow,
            white_page,
            BlendSpace::SrgbDirect,
        );

        // An opaque black descendant's own disabled-dim formula, worked
        // through by hand exactly as `components::button::disabled_dim`
        // computes it: a fully opaque `color` (`color.a == 1.0`) makes
        // `composite_over`'s `visible` step return `color` itself
        // regardless of what it paints over, so the whole result reduces
        // to `ambient`'s own channel value times the CSS `disabled:
        // opacity-50` factor.
        let resolved = ambient.r * 0.5;

        // #1270: the Card now resolves its shadow so the painter paints the
        // recipe's CSS alpha (0.1 per layer), not 0.6 of it, so the fold is
        // `0.5 + 0.5 * 0.9 * 0.9` and the figure is 0.4525, not the old 0.4709.
        let review_figure = 0.4525;
        assert!(
            (resolved - review_figure).abs() < 0.0001,
            "flat-fold ambient background resolved to {resolved}, not the review's own \
             exact worked-example figure {review_figure} — #533 review round 7's `0.6` \
             blur-opacity fudge (see `card_ambient_background`'s own doc) has regressed"
        );
    }

    /// Isolates round 7's own fix — unlike the test above (which depends
    /// on this theme's real `card_shadow` tokens, and would also pass if a
    /// future token change happened to compensate for a dropped `0.6`
    /// factor), this pins the `0.6` scaling directly against synthetic,
    /// round-number shadow layers, independent of any theme token.
    /// `fill`'s own alpha is `0.0` (fully transparent) so the final
    /// `composite_over(fill, ...)` step is a pure pass-through
    /// (`blend_channel` with `fg_a == 0.0` always returns `bg_c`
    /// unchanged) — isolating the shadow-folding loop's own two
    /// iterations from the fill step entirely.
    ///
    /// Hand-derived: each layer is black at `color.a: 0.5`, so its real
    /// effective alpha (after round 7's `* 0.6` fudge) is `0.3`. Starting
    /// from white (`1.0`): layer 1 → `0.0 * 0.3 + 1.0 * 0.7 = 0.7`; layer 2
    /// → `0.0 * 0.3 + 0.7 * 0.7 = 0.49`. Without the fudge (the round 7
    /// bug) this would instead fold at the raw `0.5` alpha: `0.0 * 0.5 +
    /// 1.0 * 0.5 = 0.5`, then `0.0 * 0.5 + 0.5 * 0.5 = 0.25` — far enough
    /// from `0.49` that a dropped fudge can't pass by coincidence.
    #[test]
    fn card_ambient_background_scales_each_shadow_layer_by_the_renderers_own_blur_opacity_fudge() {
        let shadow_layer = ShadowStyle {
            color: Color::rgba(0.0, 0.0, 0.0, 0.5),
            blur_radius: 0.0,
            spread: 0.0,
            offset_x: 0.0,
            offset_y: 0.0,
        };
        let transparent_fill = Color::rgba(0.0, 0.0, 0.0, 0.0);
        let white_page = Color::rgba(1.0, 1.0, 1.0, 1.0);

        let ambient = card_ambient_background(
            transparent_fill,
            Some([shadow_layer, shadow_layer]),
            white_page,
            BlendSpace::SrgbDirect,
        );

        assert!(
            (ambient.r - 0.49).abs() < 0.0001,
            "two 0.5-alpha black shadow layers over white, folded at the renderer's real \
             0.6-scaled alpha, must resolve to 0.49 (got {}) — resolving to 0.25 instead \
             would mean the 0.6 blur-opacity fudge was dropped",
            ambient.r
        );
    }

    #[test]
    fn table_columns_stay_aligned_across_rows_when_cells_share_a_width_class() {
        // #274 review round 2 (fixture discipline) / round 3
        // (`mikui_layout::flex::layout_table` now negotiates every
        // column's width once, across every row, before any row is laid
        // out — see `Table`'s own doc comment). This pins both halves:
        // the matching cell in every row still needs the same width
        // class (`w-40`/`w-24` here), and once it has one, every row's
        // matching column must land at the exact same x.
        use mikui_core::components::{Table, TableCell, TableRow as CoreTableRow};

        let core = CoreMikui::new().child(
            Table::new()
                .header(
                    CoreTableRow::new()
                        .cell(TableCell::header_text("Name").class("w-40"))
                        .cell(TableCell::header_text("Status").class("w-24")),
                )
                .row(
                    CoreTableRow::new()
                        .cell(TableCell::text("Ada").class("w-40"))
                        .cell(TableCell::text("Active").class("w-24")),
                )
                .row(
                    CoreTableRow::new()
                        .cell(TableCell::text("Alexandria Hopkins").class("w-40"))
                        .cell(TableCell::text("Invited").class("w-24")),
                ),
        );
        let out = walk(&core);
        let texts = text_primitives(&out.scene);

        let x_of = |content: &str| -> f32 {
            texts
                .iter()
                .find(|t| t.content == content)
                .unwrap_or_else(|| panic!("no text primitive with content {content:?}"))
                .rect
                .origin
                .x
        };

        let name_col_x = x_of("Name");
        let status_col_x = x_of("Status");
        for (name, status) in [("Ada", "Active"), ("Alexandria Hopkins", "Invited")] {
            assert!(
                (x_of(name) - name_col_x).abs() < 0.01,
                "{name:?}'s column must align with the header's \"Name\" column"
            );
            assert!(
                (x_of(status) - status_col_x).abs() < 0.01,
                "{status:?}'s column must align with the header's \"Status\" column"
            );
        }
        assert!(
            status_col_x > name_col_x,
            "the Status column must sit to the right of the Name column"
        );
    }

    #[test]
    fn table_columns_stay_aligned_across_rows_even_when_the_table_must_shrink() {
        // #274 review round 3 (P1): the round-2 test above only exercised
        // an *ample*-space viewport, where every row's `w-*` cells never
        // have to shrink below their own basis — the review's own
        // reproduction showed alignment breaking specifically once a
        // narrow viewport forces a shrink (matching `w-24` cells landed
        // at x=50 in one row and x=80 in another). Same fixture, narrow
        // enough (120px) that `w-40`+`w-24` (224px of content) must
        // shrink, with rows whose content width differs ("Ada" vs.
        // "Alexandria Hopkins") so a per-row shrink floor would diverge.
        use mikui_core::components::{Table, TableCell, TableRow as CoreTableRow};

        let core = CoreMikui::new().child(
            Table::new()
                .header(
                    CoreTableRow::new()
                        .cell(TableCell::header_text("Name").class("w-40"))
                        .cell(TableCell::header_text("Status").class("w-24")),
                )
                .row(
                    CoreTableRow::new()
                        .cell(TableCell::text("Ada").class("w-40"))
                        .cell(TableCell::text("Active").class("w-24")),
                )
                .row(
                    CoreTableRow::new()
                        .cell(TableCell::text("Alexandria Hopkins").class("w-40"))
                        .cell(TableCell::text("Invited").class("w-24")),
                ),
        );
        let out = walk_with_viewport(&core, Size::new(120.0, 600.0));
        let texts = text_primitives(&out.scene);

        let x_of = |content: &str| -> f32 {
            texts
                .iter()
                .find(|t| t.content == content)
                .unwrap_or_else(|| panic!("no text primitive with content {content:?}"))
                .rect
                .origin
                .x
        };

        let status_col_x = x_of("Status");
        for status in ["Active", "Invited"] {
            assert!(
                (x_of(status) - status_col_x).abs() < 0.01,
                "{status:?}'s column must stay aligned with the header's \"Status\" column even while the table shrinks, got {} vs {status_col_x}",
                x_of(status)
            );
        }
    }
}
