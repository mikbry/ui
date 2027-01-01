//! `button` / `button_with` — two-state push button.
//!
//! `button` is the themed entry point: shadcn-style `variant` + `size` resolve
//! through [`WgpuTheme`] so a theme swap is a one-line change at every call
//! site. `button_with` is the escape hatch that takes a pre-resolved
//! [`ButtonStyle`] for one-off looks the theme does not cover.
//!
//! ## Disabled, focus ring, touch target (#186)
//!
//! `disabled` and `focused` are supplied by the caller each frame, the same
//! immediate-mode contract as [`ButtonState`] and `text_field_editable`'s
//! `caret_visible` — this module never tracks interaction state itself.
//! `disabled` dims the resolved chrome/label via [`disabled_dim`] (#506) so
//! a disabled button reads as visually distinct regardless of variant, and
//! both `button`/`button_with` return [`ButtonRegions`] whose `hit_rect` is
//! `None` for a disabled button — a caller that only ever registers
//! `hit_rect.map(...)`/`if let Some(hit_rect) = ...` into its hit-test layout
//! structurally cannot fire a disabled button's action. `focused` draws an
//! outer ring ([`ButtonStyle::focus_ring_color`]) flush against the
//! button's own edge, [`FOCUS_RING_HALO_WIDTH_PX`] wide — matching shadcn's own
//! `focus-visible:ring-[3px]` box-shadow convention (zero offset, not an
//! `outline-offset`-style gap, #480) — driven only by this explicit flag,
//! never by mouse position, so a mouse hover alone never produces a ring.
//! Wiring an actual keyboard/gamepad focus-traversal manager to set
//! `focused` is tracked separately (#203); this module only renders the
//! signal it's handed.
//!
//! When enabled, `hit_rect` is `rect` expanded to at least
//! [`MIN_TOUCH_TARGET_PX`] on each axis (via
//! [`crate::types::Rect::expand_to_min_size`]) — the *visual* button can
//! stay small (e.g. an icon button) while the clickable/tappable area still
//! meets a touch-friendly minimum, mirroring [`super::slider::SliderRegions`]'s
//! `hit_rect` pattern.
//!
//! ## Chrome rendering (#140)
//!
//! The rounded-rect fill + border forks on the `slug` feature, resolved at
//! compile time in [`emit_chrome`] (two separate definitions below, each
//! `#[cfg]`-gated): off, it is the pre-existing triangulated [`Quad`], its
//! corners faceted by the native tessellator (#212); on, it is two
//! [`Primitive::VectorPath`]s — a fill-only rounded rect at the full rect
//! size, and a stroke-only rounded rect inset by half the border width
//! (Sprint 8 Wave 2 — `card`/`dot` follow the same shape in #141/#142). The
//! inset keeps the border's *outer* edge flush with `rect`, matching the
//! triangulated tessellator (its border ring starts exactly at `rect`'s own
//! boundary and never extends past it) — a plain shared centreline would
//! stroke outward past `rect` by half the border width (#213 Codex round 1).
//! [`emit_chrome`]'s own fork is entirely internal — it never sees
//! `disabled`/`focused`, which are handled once in `button_with` by dimming
//! the colors handed to it and, for the ring, by a separate always-`Quad`
//! [`emit_focus_ring`] call (a focus ring is a plain decorative outline, not
//! part of the `Quad`-vs-`VectorPath` chrome-fidelity contract #213 guards).

use crate::scene::{Quad, Scene, Stroke};
use crate::theme::{ButtonSize, ButtonState, ButtonStyle, ButtonVariant, WgpuTheme};
use crate::types::{
    linear_to_srgb, srgb_to_linear, Color, CornerRadii, Insets, Point, Rect, Size, TextAlign,
    TextStyle,
};

#[cfg(feature = "slug")]
use crate::scene::PlacedVectorPath;
#[cfg(feature = "slug")]
use mikui_vector::{Bounds, FillRule, PathCommand, Stroke as PathStroke, Vec2, VectorPath};

use super::label;

/// Minimum clickable/tappable hit-target size (Apple HIG / Material both
/// land on 44-48px; this picks the 44px floor shared by both) (#186). A
/// button's *visual* rect may be smaller — e.g. a compact `ButtonSize::Icon`
/// — so `hit_rect` in [`ButtonRegions`] expands up to this floor rather than
/// shrinking the rendered chrome.
pub const MIN_TOUCH_TARGET_PX: f32 = 44.0;

/// Alpha multiplier applied to a disabled button's fill/stroke/label so it
/// reads as visually distinct regardless of variant (#186).
///
/// No longer used by `Button`'s own disabled dimming (#506: see
/// [`disabled_dim`]/[`DISABLED_CSS_ALPHA_FACTOR`]) — this nominal alpha fed
/// straight into this renderer's linear-light blend (ADR 0006) read far
/// more washed-out than shadcn's `disabled:opacity-50`, the same
/// linear-vs-sRGB divergence ADR 0006/#433 already fixed for `Input`'s
/// idle fill. Still the dim of a disabled Input Group's add-on text —
/// unaffected by #506, a separate widget outside this issue's scope.
pub(crate) const DISABLED_ALPHA_FACTOR: f32 = 0.45;

/// The sRGB-space factor shadcn's own `disabled:opacity-50` composites a
/// disabled element's chrome at (#506) — the *group* opacity [`disabled_dim`]
/// applies, distinct from the pre-#506 [`DISABLED_ALPHA_FACTOR`] this
/// renderer fed directly into its own linear-light blend.
pub(crate) const DISABLED_CSS_ALPHA_FACTOR: f32 = mikui_style::button::DISABLED_OPACITY;

// `BlendSpace` lives in `mikui-color` (renderer-neutral); this crate keeps
// the type at its old path. The Graphics-specific notes that used to be its
// doc:
//
// Which space resolving a layer's real, *enabled*-looking painted
// appearance (and the ambient-backdrop cascade feeding it) must blend in —
// the same space, and the same raw alpha, the render pipeline actually
// painting this element already uses when it paints the element enabled
// (#506 review round 8, correcting round 7's "sRGB unconditionally" claim,
// which was wrong for native). This does NOT govern `disabled_dim`'s
// separate, final group-opacity lerp, which always runs in
// [`SrgbDirect`](Self::SrgbDirect) regardless of this type (#506 review
// round 10) — see `disabled_dim`'s own doc for why that step is a
// document-level CSS semantic, not a pipeline-specific rendering detail.
//
// A disabled-state bake's painted-appearance step (and the ambient-backdrop
// cascade, `WgpuRenderCtx::current_background`, threaded through
// `render_card`/`render_view`) must reproduce what's *really visible* at a
// point in the paint order, not a space this renderer picks independently
// of how that point actually gets painted. Two real paint pipelines
// disagree on that space in this codebase: this renderer's own native GPU
// blend (ADR 0006) composites in physically-correct linear light with the
// raw alpha as given — [`Linear`](Self::Linear); CSS/browser alpha
// compositing (and so the embedded/web canvas path's `EncodedUnorm`
// target, #506 review round 7's own ground truth) never linearizes —
// [`SrgbDirect`](Self::SrgbDirect). Baking a layer's real, enabled
// appearance with the wrong one produces a real, visible mismatch: a
// 50%-opaque white layer over black bakes to `128/255` under `SrgbDirect`
// but genuinely displays at `~188/255` wherever the paint pipeline is
// actually `Linear` — round 7's mistake was assuming the former is always
// "the CSS-correct answer," when a `Linear` pipeline's own real, enabled
// paint of that same layer is `~188/255`, not `128/255`.
//erive(Debug, Clone, Copy, PartialEq, Eq)]
pub use mikui_color::BlendSpace;

/// One channel of `fg` (alpha `fg_a`) blended over one channel of `bg`
/// (alpha `bg_a`), in `space`, given the pair's already-computed Porter-Duff
/// "over" result alpha `out_a` (shared by every channel of one
/// [`composite_over`] call, so it's computed once there, not three times
/// here). The single primitive every blend in this module routes through —
/// the ambient-backdrop cascade, fill-over-backdrop, stroke-over-fill, and
/// label-over-fill all pass whichever `space` the render pipeline painting
/// this frame actually uses; the final group-opacity lerp (#506 review
/// round 10) always passes [`BlendSpace::SrgbDirect`] instead, since that
/// step models a document-level CSS semantic, not a pipeline-specific
/// rendering detail — see [`disabled_dim`]'s own doc. Routing both through
/// this one primitive still means no call site re-derives its own
/// blend-space math by hand.
///
/// #558 vibrancy review round 6: generalized from a `bg_a == 1` special
/// case (`fg_c * fg_a + bg_c * (1.0 - fg_a)`, no `bg_a` term at all) to the
/// real straight-alpha "over" formula, `(fg_c * fg_a + bg_c * bg_a * (1.0 -
/// fg_a)) / out_a`, divided out of its own premultiplied form. Substituting
/// `bg_a = 1.0` (every pre-#558 caller, and every caller today whenever the
/// window isn't actually transparent) makes `out_a` exactly `1.0` too, and
/// the formula above reduces algebraically to the old one term-for-term —
/// this is a strict generalization, not a new conditional branch, so the
/// opaque path is bit-identical.
fn blend_channel(fg_c: f32, fg_a: f32, bg_c: f32, bg_a: f32, out_a: f32, space: BlendSpace) -> f32 {
    if out_a <= 0.0 {
        return 0.0;
    }
    match space {
        BlendSpace::SrgbDirect => (fg_c * fg_a + bg_c * bg_a * (1.0 - fg_a)) / out_a,
        BlendSpace::Linear => {
            let fg_linear = srgb_to_linear(fg_c);
            let bg_linear = srgb_to_linear(bg_c);
            linear_to_srgb((fg_linear * fg_a + bg_linear * bg_a * (1.0 - fg_a)) / out_a)
        }
    }
}

/// The real appearance `fg` (with its own alpha, however small) takes once
/// painted on top of `bg` (with *its* own alpha, however small), in
/// `space` — the same space (and the same raw alpha) the render pipeline
/// that will actually paint `fg` there uses when it paints `fg` enabled
/// (#506 review round 8; see [`BlendSpace`]'s own doc for why this isn't
/// one fixed space).
///
/// Needed wherever a caller must know what's really visible at a point in
/// the paint order, not just the raw color a later primitive happens to
/// carry: a disabled button's border/label paint on top of its *fill*, not
/// directly on the page/card behind the button, so dimming them correctly
/// requires knowing the fill's real rendered look first — using the fill's
/// raw `(r, g, b)` instead (ignoring its own alpha) was round 3's bug.
///
/// Returns the real Porter-Duff "over" result, alpha included — **not**
/// forced opaque (#558 vibrancy review round 6). Every caller in this
/// codebase passed `bg.a == 1.0` until #558's vibrancy window mode made a
/// genuinely transparent `bg` (the real window backdrop, or nothing at
/// all) reachable; forcing `a: 1.0` here silently flattened every disabled
/// control — and the ambient `bg-*`/`Card` backdrop cascade feeding
/// it — fully opaque the instant a vibrant window's real backdrop (alpha
/// `0.0`, `WgpuApp::clear_color_for_theme`'s own vibrancy case) reached
/// this function, painting a solid patch over the live blur. Whenever
/// `bg.a == 1.0`, [`blend_channel`]'s own doc shows this reduces exactly
/// to the old hardcoded-opaque formula, so the opaque path is unaffected.
pub(crate) fn composite_over(fg: Color, bg: Color, space: BlendSpace) -> Color {
    let out_a = fg.a + bg.a * (1.0 - fg.a);
    Color {
        r: blend_channel(fg.r, fg.a, bg.r, bg.a, out_a, space),
        g: blend_channel(fg.g, fg.a, bg.g, bg.a, out_a, space),
        b: blend_channel(fg.b, fg.a, bg.b, bg.a, out_a, space),
        a: out_a,
    }
}

/// Dims `color` to shadcn's `disabled:opacity-50` look (#506). Two distinct
/// steps, two distinct spaces (#506 review round 10 — round 8's claim that
/// *every* step follows `space` was itself wrong):
///
/// 1. What `color` actually looks like once really painted — `visible`,
///    below — resolves in `space`, matching whichever space the render
///    pipeline painting this frame actually blends in (see [`BlendSpace`]'s
///    own doc). This models the renderer's own internal compositing of
///    overlapping layers within a single frame, which genuinely does differ
///    by pipeline (native's physically-correct linear light vs. the
///    browser/`EncodedUnorm` path's direct sRGB).
/// 2. The final 50% group-opacity lerp — `visible` toward `backdrop` — is a
///    *document-level* CSS semantic (`opacity: 0.5`'s own alpha
///    compositing), not an internal GPU rendering detail, and CSS alpha
///    compositing is always direct sRGB, on every target, regardless of
///    what pipeline produced the colors feeding into it. This step always
///    runs in [`BlendSpace::SrgbDirect`], never `space`: an opaque black
///    layer over an opaque white backdrop must land on sRGB 128/255 (CSS
///    `opacity: 0.5`'s real result) on every renderer, not on native's own
///    linear-light round-trip (~188/255), which is correct for compositing
///    overlapping draw calls within a frame but wrong for this
///    user-visible, pipeline-independent blend.
///
/// CSS `opacity` doesn't apply an independent alpha multiply to each layer
/// of an element and then composite those layers — it renders the element's
/// whole (opaque) subtree once, then blends that single already-rendered
/// result toward whatever's really behind the *whole element* by ONE
/// factor. Dimming each layer independently against its own immediate
/// neighbor and composing them afterwards — this helper's own first four
/// #506 review rounds — isn't equivalent: each round fixed a symptom (a
/// wrong backdrop, a double conversion, an ignored backdrop alpha, a border
/// resolved against the element's backdrop instead of the fill it actually
/// paints over) without ever matching the real group model, and a review
/// calculated real, visible mismatches each time.
///
/// `painted_over` is whatever `color` actually paints on top of in this
/// element's own paint order — the fill, for a border or label; `backdrop`
/// itself, for the fill — resolved internally via [`composite_over`], so
/// every call site passes a raw theme color, never a half-computed
/// intermediate. `backdrop` — the real page/card color behind the *whole*
/// element, not necessarily the same as `painted_over` — is what the final
/// 50% lerp blends toward; every layer in the same element dims toward the
/// SAME `backdrop`, which is what makes this group opacity rather than N
/// independent per-layer corrections.
///
/// Returns the dimmed color with its resulting alpha. A `color` that's fully transparent by
/// design (`Link`'s borderless fill, a variant with no stroke) stays fully
/// transparent: an invisible layer is still invisible at any group
/// opacity, so painting it as an opaque `backdrop`-colored rect here would
/// be a visible regression, not a fix.
pub(crate) fn disabled_dim(
    color: Color,
    painted_over: Color,
    backdrop: Color,
    space: BlendSpace,
) -> Color {
    if color.a <= 0.0 {
        return color;
    }
    let visible = composite_over(color, painted_over, space);
    group_opacity_lerp(visible, backdrop)
}

/// [`disabled_dim`] for a label drawn by the outline text lane.
///
/// On a linear-light target that lane guesses the ground from the text's
/// colour, and a colour already faded to a middle grey is guessed wrong. So
/// the label keeps a colour near its own, at the group's alpha, and a covered
/// pixel stays close to [`disabled_dim`]'s value. Where no such colour exists,
/// as for white on a filled button, this is [`disabled_dim`].
pub(crate) fn disabled_text(
    color: Color,
    painted_over: Color,
    backdrop: Color,
    space: BlendSpace,
    outline_text: bool,
) -> Color {
    let faded = disabled_dim(color, painted_over, backdrop, space);
    let ground = disabled_dim(painted_over, backdrop, backdrop, space);
    if space != BlendSpace::Linear || !outline_text || faded.a < 1.0 || ground.a < 1.0 {
        return faded;
    }
    let alpha = DISABLED_CSS_ALPHA_FACTOR;
    let [r, g, b] = [
        (faded.r, ground.r),
        (faded.g, ground.g),
        (faded.b, ground.b),
    ]
    .map(|(faded, ground)| ground + (faded - ground) / alpha);
    // Half a byte of rounding is not out of range.
    let range = -0.002..=1.002;
    if [r, g, b].iter().all(|v| range.contains(v)) {
        Color::rgba(
            r.clamp(0.0, 1.0),
            g.clamp(0.0, 1.0),
            b.clamp(0.0, 1.0),
            alpha,
        )
    } else {
        faded
    }
}

/// [`disabled_dim`]'s own final step (#506 review round 10), factored out so
/// [`disabled_dim_border`] (#533) can reuse it after computing `visible` its
/// own, non-[`composite_over`] way. See [`disabled_dim`]'s doc for why this
/// step is always [`BlendSpace::SrgbDirect`], never a `space` parameter.
fn group_opacity_lerp(visible: Color, backdrop: Color) -> Color {
    composite_over(
        visible.multiply_alpha(DISABLED_CSS_ALPHA_FACTOR),
        backdrop,
        BlendSpace::SrgbDirect,
    )
}

/// The real, fully-resolved (fill + stroke)-combined color `quad_color`'s
/// combined fill+stroke `Quad` draw (non-`slug`, `aa_mode == 2.0`) produces
/// deep inside a border-carrying variant's stroke, before that whole draw's
/// own output composites over `backdrop` in a later, separate GPU blend
/// (#533).
///
/// `quad_color`'s own border-over-fill mix (`composed_pm`, `ui_triangles.wgsl`
/// lines ~140-148) is linear-light on EVERY render target — browser included
/// — because it is one fragment invocation's own math, computed before that
/// draw's single output color/alpha blends onto whatever's already in the
/// target; only THAT later cross-draw blend differs by target (this
/// renderer's own native linear blend vs. the browser/`EncodedUnorm` path's
/// direct sRGB blend — see [`BlendSpace`]'s own doc). [`composite_over`]
/// uses both alphas for the in-shader mix. The second composite models
/// the cross-draw blend over `backdrop` in the active color space.
///
/// Only correct for a combined-`Quad` chrome path — see
/// [`disabled_stroke_color`]'s own doc for the [`StrokeDrawShape::SeparateCrossDraw`]
/// case, where stroke and fill are two separate `VectorPath` draws and their
/// composite genuinely IS a cross-draw GPU blend varying by target like
/// everything else, with no in-shader step to mirror separately.
fn visible_border(
    stroke: Color,
    fill: Color,
    backdrop: Color,
    cross_draw_space: BlendSpace,
) -> Color {
    let in_shader = composite_over(stroke, fill, BlendSpace::Linear);
    composite_over(in_shader, backdrop, cross_draw_space)
}

/// `top` composited over `bottom` in linear light, premultiplied-alpha
/// Porter-Duff ("top over bottom"), general alpha on both inputs — the exact
/// math `ui_triangles.wgsl`'s `quad_color` runs for its combined fill+stroke
/// `Quad` (`composed_pm = stroke_pm + fill_pm * (1.0 - stroke.a)`, then
/// un-premultiplied by the combined alpha). Unlike [`composite_over`], the
/// result's own alpha is real (`top.a + bottom.a * (1.0 - top.a)`, `< 1.0`
/// whenever both inputs are translucent), not forced to `1.0` — `bottom`
/// here is a second paint layer, not an opaque ambient backdrop.
/// [`disabled_dim`]'s shape, specialized to a border-carrying variant's
/// stroke via [`visible_border`] instead of a plain [`composite_over`]
/// (#533) — see that function's own doc for why the border needs its own
/// path. `stroke`/`fill` are both the node's real, un-dimmed theme colors;
/// `cross_draw_space` is the real per-target space the (fill+stroke)-combined
/// draw's own GPU blend over `backdrop` runs in.
fn disabled_dim_border(
    stroke: Color,
    fill: Color,
    backdrop: Color,
    cross_draw_space: BlendSpace,
) -> Color {
    if stroke.a <= 0.0 {
        return stroke;
    }
    let visible = visible_border(stroke, fill, backdrop, cross_draw_space);
    group_opacity_lerp(visible, backdrop)
}

/// Whether a border-carrying variant's stroke-over-fill composite is a
/// single in-shader linear mix inside one combined [`Quad`] draw, or a
/// genuine cross-draw GPU blend between two separate draws — see
/// [`disabled_stroke_color`]'s own doc for which formula each needs.
///
/// #533 review P2: this used to be picked by a blanket `#[cfg(feature =
/// "slug")]` on [`disabled_stroke_color`] itself, on the (wrong) premise
/// that `slug` on means every border-carrying button paints as two
/// separate `VectorPath` draws. That premise only holds for this module's
/// own low-level [`emit_chrome`] (whose two definitions really do fork
/// that way) — [`crate::walker::render_button`], the real tree-walked
/// paint path every actual `mikui_runtime::Node::Button` goes through,
/// always emits one combined `Primitive::Quad` with both `fill` and
/// `stroke` set, in *every* build, `slug` included (see its own doc
/// comment). Under `slug` — this crate's own default feature — every
/// tree-walked disabled border-carrying button was therefore silently
/// computed with the wrong (cross-draw) formula. Now an explicit
/// parameter the caller sets from what it actually draws, not from a
/// global feature flag.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
// `SeparateCrossDraw` is only ever constructed from `button_with`'s own
// `#[cfg(feature = "slug")]` arm (this module's `emit_chrome` is the one
// real two-draw case) — without `slug`, that arm doesn't exist, so the
// variant is otherwise dead by construction, not by mistake.
#[cfg_attr(not(feature = "slug"), allow(dead_code))]
pub(crate) enum StrokeDrawShape {
    /// One combined `Quad` draw, fill and stroke mixed in-shader
    /// (`quad_color`'s `aa_mode == 2.0` path) — [`crate::walker::
    /// render_button`]'s own geometry, in every build, and this module's
    /// own non-`slug` [`emit_chrome`].
    Combined,
    /// Two separate draws (a fill-only and a stroke-only `VectorPath`,
    /// this module's own `slug` [`emit_chrome`]) whose composite is a
    /// genuine cross-draw GPU blend, no in-shader step to mirror.
    SeparateCrossDraw,
}

/// The real, disabled-dimmed border color for a border-carrying button
/// variant (#533), picking its formula from `shape` — the caller's own
/// account of what it's actually about to draw (#533 review P2; see
/// [`StrokeDrawShape`]'s own doc for why this is no longer a blanket
/// `#[cfg(feature = "slug")]` fork) — not by recomputing it from the
/// crate's `slug` feature. `fill` and `visible_fill` are both supplied so
/// either arm has exactly what it needs without computing the other's
/// input: `fill` is the node's real, un-dimmed fill (what the border mixes
/// with in-shader, [`StrokeDrawShape::Combined`]); `visible_fill` is that
/// same fill already composited over `backdrop` at `cross_draw_space`
/// (what the border's own, separate GPU draw blends over,
/// [`StrokeDrawShape::SeparateCrossDraw`]) — callers already compute
/// `visible_fill` for the label's own dimming, so this never derives a
/// second copy.
pub(crate) fn disabled_stroke_color(
    stroke: Color,
    fill: Color,
    visible_fill: Color,
    backdrop: Color,
    cross_draw_space: BlendSpace,
    shape: StrokeDrawShape,
) -> Color {
    match shape {
        StrokeDrawShape::Combined => disabled_dim_border(stroke, fill, backdrop, cross_draw_space),
        StrokeDrawShape::SeparateCrossDraw => {
            disabled_dim(stroke, visible_fill, backdrop, cross_draw_space)
        }
    }
}

/// Gap, in px, [`emit_inset_focus_ring`] leaves between the element's own
/// edge and where its own stroke begins (#186/#390). Widget-intrinsic
/// geometry, not a themed token — see [`DISABLED_ALPHA_FACTOR`]'s doc
/// comment. Unused by [`emit_focus_ring`] (#480): that outset ring now
/// sits flush against the edge, with no gap — see
/// [`FOCUS_RING_HALO_WIDTH_PX`].
const FOCUS_RING_GAP_PX: f32 = 2.0;

/// Stroke width, in px, of [`emit_inset_focus_ring`]'s ring (#186/#390).
const FOCUS_RING_WIDTH_PX: f32 = 2.0;

/// Stroke width, in px, of [`emit_focus_ring`]'s outer ring (#480):
/// shadcn's `focus-visible:ring-[3px]` convention, flush against the
/// focused element's own edge with no gap (a plain CSS
/// `box-shadow: 0 0 0 3px …` ring, unlike an `outline-offset`-style gap).
/// Distinct from [`FOCUS_RING_WIDTH_PX`] — [`emit_inset_focus_ring`]
/// (#390) keeps its own, pre-existing geometry unchanged; only the
/// outset Button/`TextField` real-keyboard-focus ring adopts shadcn's
/// shape here. `pub(crate)` so [`crate::walker::render_text_field`] can
/// paint the same halo shape for a focused `TextField` (#480).
pub(crate) const FOCUS_RING_HALO_WIDTH_PX: f32 = mikui_style::button::FOCUS_WIDTH as f32;

/// Alpha shadcn's own focus-ring box-shadow is composited at
/// (`color-mix(in oklab, var(--ring) 50%, transparent)`, #480) — callers
/// of [`emit_focus_ring`] scale their ring color by this before passing
/// it in, rather than painting at full opacity. `pub(crate)` for the same
/// reason as [`FOCUS_RING_HALO_WIDTH_PX`].
pub(crate) const FOCUS_RING_HALO_ALPHA: f32 = 0.5;

/// Regions [`button`]/[`button_with`] hand back for the caller to hit-test
/// and lay out, mirroring [`super::slider::SliderRegions`] (#186).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ButtonRegions {
    /// The rect actually painted — unchanged from the caller's input `rect`.
    pub visual_rect: Rect,
    /// Where the caller should hit-test pointer/touch input: `visual_rect`
    /// expanded to [`MIN_TOUCH_TARGET_PX`] on each axis, or `None` when the
    /// button is disabled. A caller that only ever registers `Some(rect)`
    /// into its hit-test layout can never make a disabled button fire.
    pub hit_rect: Option<Rect>,
}

/// Low-level two-state button. Takes a pre-resolved `ButtonStyle` — reserved
/// for callers that need a one-off style. Most call sites should use the
/// themed [`button`] instead.
///
/// `disabled` dims the chrome/label and suppresses `hit_rect`; `focused`
/// draws the style's `focus_ring_color` outset from `rect`. Both are
/// caller-supplied every frame — see the module doc.
///
/// Set `supports_disabled_layers` for a standalone renderer, including a
/// vibrant window. Its GPU compositor applies opacity to the finished group.
#[allow(clippy::too_many_arguments)]
pub fn button_with(
    scene: &mut Scene,
    rect: Rect,
    label_text: &str,
    state: ButtonState,
    disabled: bool,
    focused: bool,
    style: &ButtonStyle,
    supports_disabled_layers: bool,
) -> ButtonRegions {
    let (mut fill, mut stroke_color, mut label_color) = match state {
        ButtonState::Idle => (style.idle_fill, style.idle_stroke, style.idle_label),
        ButtonState::Active => (style.active_fill, style.active_stroke, style.active_label),
    };
    let use_layer = disabled && supports_disabled_layers;
    if disabled && !use_layer {
        // #506 review round 5: `disabled_dim` now reproduces CSS group
        // opacity directly (see its own doc comment). The fill paints
        // directly on `disabled_backdrop`; the border and label paint on
        // top of the *fill* (round 4's own bug: resolving the border
        // against `disabled_backdrop` instead of the fill it actually
        // sits on) — but every layer still dims toward the SAME
        // `disabled_backdrop`, which is what makes this group opacity.
        // `style.disabled_backdrop` is this low-level, context-free API's
        // own best-guess fallback; `crate::walker::render_button` passes
        // the real ambient backdrop from the live render context instead.
        let backdrop = style.disabled_backdrop.with_alpha(1.0);
        // This low-level, context-free API has no renderer to ask which
        // space it's really painting in — `BlendSpace::Linear` matches
        // this renderer's own native GPU blend (ADR 0006), the only
        // pipeline any real caller of `button_with` actually paints
        // through today (#506 review round 8; see `BlendSpace`'s own doc).
        let space = BlendSpace::Linear;
        let visible_fill = composite_over(fill, backdrop, space);
        // #533: the border's own composite over the fill goes through
        // `disabled_stroke_color`, not a bare `disabled_dim`/`composite_over`
        // call — see that function's own doc. `stroke_shape` mirrors
        // `emit_chrome`'s own fork just below (#533 review P2: this is
        // the one real caller where the shape genuinely does depend on
        // the `slug` feature, since this module's own `emit_chrome` is
        // what forks that way — unlike `crate::walker::render_button`,
        // which always emits one combined `Quad`).
        #[cfg(not(feature = "slug"))]
        let stroke_shape = StrokeDrawShape::Combined;
        #[cfg(feature = "slug")]
        let stroke_shape = StrokeDrawShape::SeparateCrossDraw;
        stroke_color = disabled_stroke_color(
            stroke_color,
            fill,
            visible_fill,
            backdrop,
            space,
            stroke_shape,
        );
        label_color = disabled_dim(label_color, visible_fill, backdrop, space);
        fill = disabled_dim(fill, backdrop, backdrop, space);
    }
    let label_height = style.label_style.line_height_px;
    let label_rect = Rect::new(
        Point::new(
            rect.origin.x,
            rect.origin.y + (rect.size.height - label_height) * 0.5,
        ),
        Size::new(rect.size.width, label_height),
    );
    if use_layer {
        let chrome_rect = if focused {
            rect.expand(FOCUS_RING_HALO_WIDTH_PX)
        } else {
            rect
        };
        scene.push_layer(chrome_rect.union(label_rect));
    }
    emit_chrome(
        scene,
        rect,
        fill,
        stroke_color,
        style.corner_radius,
        style.stroke_width,
    );
    if focused {
        // This context-free API has no backdrop to ask, so the halo keeps the
        // CSS alpha; the tree walker resolves it with `halo_color`.
        emit_focus_ring(
            scene,
            rect,
            style.corner_radius,
            style.focus_ring_color.multiply_alpha(FOCUS_RING_HALO_ALPHA),
        );
    }
    let text_style = TextStyle {
        align: TextAlign::Center,
        color: label_color,
        ..style.label_style
    };
    label(scene, label_rect, label_text, text_style);
    if use_layer {
        scene.pop_layer();
    }

    ButtonRegions {
        visual_rect: rect,
        hit_rect: (!disabled)
            .then(|| rect.expand_to_min_size(Size::new(MIN_TOUCH_TARGET_PX, MIN_TOUCH_TARGET_PX))),
    }
}

/// Two-state button with shadcn-style `variant` + `size`. Resolves through
/// the provided [`WgpuTheme`] so a theme swap is a one-line change at every
/// call site.
// allow: `disabled` + `focused` (#186) added alongside the existing
// variant/size/state/theme axes; bundling them into a param-struct would
// diverge from every other themed widget in this module (`chip_group` makes
// the same call for its two extra params).
#[allow(clippy::too_many_arguments)]
pub fn button(
    scene: &mut Scene,
    rect: Rect,
    label_text: &str,
    variant: ButtonVariant,
    size: ButtonSize,
    state: ButtonState,
    disabled: bool,
    focused: bool,
    theme: &WgpuTheme,
    supports_disabled_layers: bool,
) -> ButtonRegions {
    let style = theme.button_style(variant, size);
    button_with(
        scene,
        rect,
        label_text,
        state,
        disabled,
        focused,
        &style,
        supports_disabled_layers,
    )
}

/// The box of a button whose idle border is transparent, or which shows its
/// focus border. As in the recipe
/// (`background-clip: padding-box`) the fill stops inside the border, with the
/// inner radius; a border shown on focus is a layer of its own over that.
///
/// A browser paints both on whole pixels, the canvas where the layout puts
/// them. Where an edge of the box falls between two pixels, the fill reaches a
/// fifth of the line's width under it, or the page would show between the two.
pub(crate) fn clipped_button_box(
    scene: &mut Scene,
    rect: Rect,
    radii: CornerRadii,
    fill: Color,
    border: Stroke,
) {
    let inset = |edge: f32| {
        let between = (edge - edge.round()).abs() > 0.01;
        border.width
            * if between && border.color.a > 0.0 {
                0.8
            } else {
                1.0
            }
    };
    let inner = |radius: f32| (radius - border.width).max(0.0);
    scene.quad(Quad {
        rect: rect.inset(Insets {
            left: inset(rect.origin.x),
            top: inset(rect.origin.y),
            right: inset(rect.width_end()),
            bottom: inset(rect.height_end()),
        }),
        fill,
        corner_radii: CornerRadii {
            top_left: inner(radii.top_left),
            top_right: inner(radii.top_right),
            bottom_right: inner(radii.bottom_right),
            bottom_left: inner(radii.bottom_left),
        },
        stroke: None,
    });
    if border.color.a > 0.0 {
        scene.quad(Quad {
            rect,
            fill: Color::TRANSPARENT,
            corner_radii: radii,
            stroke: Some(border),
        });
    }
}

/// The colour to paint a focus halo in. `ring` carries its CSS alpha and
/// `backdrop` is what lies outside the control, under the halo, not the
/// control's own fill. CSS blends in encoded sRGB, so a linear target needs
/// another alpha, or for a tinted colour the colour CSS shows; a
/// `BlendSpace::SrgbDirect` target keeps the CSS alpha. Under a translucent
/// backdrop the real pixel is unknown and the token alpha stays.
pub(crate) fn halo_color(ring: Color, backdrop: Color, space: BlendSpace) -> Color {
    // Theme greys come out of the colour conversion a rounding error apart.
    // Treating them as grey keeps their halo translucent.
    let grey = |c: Color| (c.r - c.g).abs() < 1e-3 && (c.g - c.b).abs() < 1e-3;
    if backdrop.a < 1.0 {
        ring
    } else if grey(ring) && grey(backdrop) {
        crate::theme::css_neutral_fill(ring, backdrop, space)
    } else {
        super::choice_card::translucent(ring, backdrop, space)
    }
}

/// Stroke-only ring drawn outside `rect`, flush against the button's own
/// edge — shadcn's `focus-visible:ring-[3px]` convention (#480): a plain
/// `box-shadow` ring has zero offset, unlike an `outline-offset`-style
/// gap. A `Quad` stroke draws *inside* its own `rect` — from `rect`'s edge
/// inward by `width`, never centred on it (see
/// `push_rounded_rect_fill_and_stroke`'s inset-boundary construction, the
/// same convention [`emit_chrome`]'s
/// triangulated border relies on) — so the ring's own `rect` is outset by
/// exactly [`FOCUS_RING_HALO_WIDTH_PX`] (no added gap): that outer boundary
/// becomes the ring's *outer* edge, and the inset-by-`width` inner boundary
/// lands exactly on the button's own edge, not past it. `corner_radii`
/// grows by the same outset so the ring stays concentric with
/// `corner_radius`. `color` is painted as given — callers scale it by
/// [`FOCUS_RING_HALO_ALPHA`] (or their own halo alpha, for a `TextField`'s
/// destructive/invalid ring) before calling, matching shadcn's own
/// `ring/50` box-shadow (`color-mix(in oklab, var(--ring) 50%,
/// transparent)`) rather than painting at full opacity.
/// Always a plain [`Quad`], independent of the `slug` feature: a focus ring
/// is a decorative affordance, not part of the chrome-fidelity contract
/// `emit_chrome`'s fork guards (#213).
///
/// `pub(crate)` (#388): [`crate::walker::render_button`] — the real,
/// tree-walked `Button` paint path, as opposed to this module's standalone
/// `button`/`button_with` entry points — calls this directly once it has
/// a real keyboard-focus signal (`WgpuRenderCtx::focused_node`) to drive
/// it with, rather than reimplementing the same ring geometry a second
/// time.
pub(crate) fn emit_focus_ring(scene: &mut Scene, rect: Rect, corner_radius: f32, color: Color) {
    emit_focus_ring_with_radii(scene, rect, CornerRadii::all(corner_radius), color);
}

pub(crate) fn emit_focus_ring_with_radii(
    scene: &mut Scene,
    rect: Rect,
    radii: CornerRadii,
    color: Color,
) {
    emit_halo(scene, rect, radii, 0.0, color);
}

/// The focus or invalid halo, which also reaches `under` px inward, below a
/// border that is painted after it.
pub(crate) fn emit_halo(
    scene: &mut Scene,
    rect: Rect,
    radii: CornerRadii,
    under: f32,
    color: Color,
) {
    emit_halo_of(scene, rect, radii, FOCUS_RING_HALO_WIDTH_PX, under, color);
}

/// [`emit_halo`] of another width, as one that moves has.
pub(crate) fn emit_halo_of(
    scene: &mut Scene,
    rect: Rect,
    radii: CornerRadii,
    width: f32,
    under: f32,
    color: Color,
) {
    emit_outset(scene, rect, radii, width, width + under, color);
}

/// A CSS `box-shadow: 0 0 0 width color` around a box with `radii`.
pub(crate) fn emit_ring(
    scene: &mut Scene,
    rect: Rect,
    radii: CornerRadii,
    width: f32,
    color: Color,
) {
    emit_outset(scene, rect, radii, width, width, color);
}

/// A stroke of `width` whose outer edge is `outset` outside `rect`.
pub(crate) fn emit_outset(
    scene: &mut Scene,
    rect: Rect,
    radii: CornerRadii,
    outset: f32,
    width: f32,
    color: Color,
) {
    scene.quad(Quad {
        rect: rect.expand(outset),
        fill: Color::TRANSPARENT,
        corner_radii: CornerRadii {
            top_left: radii.top_left + outset,
            top_right: radii.top_right + outset,
            bottom_left: radii.bottom_left + outset,
            bottom_right: radii.bottom_right + outset,
        },
        stroke: Some(Stroke { color, width }),
    });
}

/// Stroke-only ring drawn *inside* `rect`, the mirror image of
/// [`emit_focus_ring`]: its outer edge sits [`FOCUS_RING_GAP_PX`] in from
/// `rect`'s own edge, and the [`FOCUS_RING_WIDTH_PX`]-wide stroke continues
/// inward from there — so the whole ring, gap included, always stays inside
/// `rect`, never past it. `corner_radii` shrinks by the same inset (clamped
/// to 0) so the ring stays concentric with `corner_radius`.
///
/// Exists because [`emit_focus_ring`]'s outset convention assumes the
/// focused element has margin around it to outset *into* — true for a
/// `Button` (CSS's `focus-visible` default), but not for a `ScrollArea`,
/// which routinely fills its parent's clip region edge to edge (#390 review
/// round 2): an outset ring painted there gets scissored away entirely by
/// whatever clip scope is active once this `ScrollArea`'s own `push_clip`
/// scope has already been popped — an ancestor `ScrollArea`'s still-active
/// clip when nested, or the canvas/window bounds at the top level — making
/// the "focused" affordance invisible even though keyboard focus/paging
/// both work correctly — the same idea as Tailwind's `ring-inset` utility
/// or a negative CSS `outline-offset`, used for exactly this case: an
/// element with no surrounding margin to outset a ring into. `pub(crate)`
/// for the same reason as [`emit_focus_ring`]:
/// [`crate::walker::render_scroll_area`] is its only caller.
pub(crate) fn emit_inset_focus_ring(
    scene: &mut Scene,
    rect: Rect,
    corner_radius: f32,
    color: Color,
) {
    let inset = FOCUS_RING_GAP_PX;
    scene.quad(Quad {
        rect: rect.expand(-inset),
        fill: Color::TRANSPARENT,
        corner_radii: CornerRadii::all((corner_radius - inset).max(0.0)),
        stroke: Some(Stroke {
            color,
            width: FOCUS_RING_WIDTH_PX,
        }),
    });
}

/// Triangulated rounded-rect fill + border. `corner_radii` is faceted into a
/// many-sided polygon by `tessellation::tessellate_quad` (#212) — rounded,
/// but with hard, non-anti-aliased edges, unlike the vector lane's true
/// curve below.
#[cfg(not(feature = "slug"))]
fn emit_chrome(
    scene: &mut Scene,
    rect: Rect,
    fill: Color,
    stroke_color: Color,
    corner_radius: f32,
    stroke_width: f32,
) {
    scene.quad(Quad {
        rect,
        fill,
        corner_radii: CornerRadii::all(corner_radius),
        stroke: Some(Stroke {
            color: stroke_color,
            width: stroke_width,
        }),
    });
}

/// Vector rounded-rect fill + border (#140): a fill-only [`VectorPath`] at
/// the full `rect`, plus a *separate* stroke-only [`VectorPath`] whose
/// centreline is inset by half the border width on every side (and whose
/// corner radius shrinks to match). Stroking that inset centreline with the
/// full `stroke_width` expands it back out by the same half-width, so the
/// border's outer edge lands exactly on `rect`'s boundary — never past it —
/// matching the triangulated [`Quad`] below, whose border strips are drawn
/// fully inside `rect` from `rect.origin`. `stroke` uses the theme width with
/// default (butt/miter, no dash) caps/joins per the issue's scope.
#[cfg(feature = "slug")]
fn emit_chrome(
    scene: &mut Scene,
    rect: Rect,
    fill: Color,
    stroke_color: Color,
    corner_radius: f32,
    stroke_width: f32,
) {
    let w = rect.size.width.max(0.0);
    let h = rect.size.height.max(0.0);
    // Bottom-left anchor in the Slug lane's y-up local path space — see
    // `rounded_rect_path`'s doc comment for why this is the bottom-left (not
    // top-left) corner.
    scene.vector_path(PlacedVectorPath {
        path: std::sync::Arc::new(rounded_rect_path(rect.size, corner_radius)),
        stroke: None,
        stroke_color,
        fill_color: Some(fill),
        origin_px: [rect.origin.x, rect.origin.y + h],
        scale_px_per_unit: 1.0,
    });

    let half = stroke_width.max(0.0) * 0.5;
    let inset_size = Size::new((w - stroke_width).max(0.0), (h - stroke_width).max(0.0));
    let inset_radius = (corner_radius - half).max(0.0);
    scene.vector_path(PlacedVectorPath {
        path: std::sync::Arc::new(rounded_rect_path(inset_size, inset_radius)),
        stroke: Some(PathStroke::new(stroke_width)),
        stroke_color,
        fill_color: None,
        // The inset rect's own bottom-left anchor: `rect`'s anchor shifted
        // inward by `half` on both axes (screen x grows right, screen y here
        // shrinks toward `rect`'s top as local y grows — see the module doc).
        origin_px: [rect.origin.x + half, rect.origin.y + h - half],
        scale_px_per_unit: 1.0,
    });
}

/// Build a closed rounded-rect outline via `moveTo` + `lineTo` + `quadTo` for
/// each of the 4 corners, in the Slug lane's **y-up** local path space (the
/// same convention a glyph outline uses — see [`PlacedVectorPath`]'s
/// placement contract: "matches the Slug glyph lane so a path scales with
/// zoom exactly like a glyph"). Local `(0, 0)` is the rect's bottom-left and
/// local `(w, h)` its top-right, so the caller anchors `origin_px` at the
/// rect's bottom-left screen position (`[rect.origin.x, rect.origin.y +
/// rect.size.height]`), not its top-left — getting this backwards would
/// render the whole shape flipped above the rect instead of filling it.
///
/// `radius` is clamped to half the shorter side so a small button (or a
/// theme radius larger than the button itself) never produces a
/// self-intersecting path.
#[cfg(feature = "slug")]
fn rounded_rect_path(size: Size, radius: f32) -> VectorPath {
    let w = size.width.max(0.0);
    let h = size.height.max(0.0);
    let r = radius.max(0.0).min(w.min(h) * 0.5);
    let commands = vec![
        PathCommand::MoveTo(Vec2::new(r, 0.0)),
        PathCommand::LineTo(Vec2::new(w - r, 0.0)),
        PathCommand::QuadTo {
            control: Vec2::new(w, 0.0),
            to: Vec2::new(w, r),
        },
        PathCommand::LineTo(Vec2::new(w, h - r)),
        PathCommand::QuadTo {
            control: Vec2::new(w, h),
            to: Vec2::new(w - r, h),
        },
        PathCommand::LineTo(Vec2::new(r, h)),
        PathCommand::QuadTo {
            control: Vec2::new(0.0, h),
            to: Vec2::new(0.0, h - r),
        },
        PathCommand::LineTo(Vec2::new(0.0, r)),
        PathCommand::QuadTo {
            control: Vec2::new(0.0, 0.0),
            to: Vec2::new(r, 0.0),
        },
        PathCommand::Close,
    ];
    VectorPath::new(
        commands,
        FillRule::NonZero,
        Bounds::new(Vec2::ZERO, Vec2::new(w, h)),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::scene::Primitive;
    use crate::types::Size;

    #[cfg(not(feature = "slug"))]
    fn first_fill(scene: &Scene) -> Option<Color> {
        scene.primitives.iter().find_map(|p| match p {
            Primitive::Quad(q) => Some(q.fill),
            _ => None,
        })
    }

    #[cfg(feature = "slug")]
    fn first_fill(scene: &Scene) -> Option<Color> {
        scene.primitives.iter().find_map(|p| match p {
            Primitive::VectorPath(v) => v.fill_color,
            _ => None,
        })
    }

    #[cfg(not(feature = "slug"))]
    fn first_stroke_color(scene: &Scene) -> Option<Color> {
        scene
            .primitives
            .iter()
            .find_map(|p| match p {
                Primitive::Quad(q) => q.stroke.as_ref(),
                _ => None,
            })
            .map(|s| s.color)
    }

    #[cfg(feature = "slug")]
    fn first_stroke_color(scene: &Scene) -> Option<Color> {
        scene.primitives.iter().find_map(|p| match p {
            Primitive::VectorPath(v) if v.stroke.is_some() => Some(v.stroke_color),
            _ => None,
        })
    }

    #[test]
    fn a_label_no_colour_can_stand_for_stays_faded() {
        let (white, black) = (
            Color::from_srgb(1.0, 1.0, 1.0),
            Color::from_srgb(0.0, 0.0, 0.0),
        );
        let linear = BlendSpace::Linear;
        // White on a filled black button on a white page.
        assert_eq!(
            disabled_text(white, black, white, linear, true),
            disabled_dim(white, black, white, linear)
        );
        // Black on the page keeps its colour, at the group's alpha.
        assert_eq!(
            disabled_text(black, white, white, linear, true),
            black.with_alpha(DISABLED_CSS_ALPHA_FACTOR)
        );
        // Other text lanes and targets have no coverage curve.
        for (space, outline) in [(linear, false), (BlendSpace::SrgbDirect, true)] {
            assert_eq!(
                disabled_text(black, white, white, space, outline),
                disabled_dim(black, white, white, space)
            );
        }
    }

    #[test]
    fn small_button_paints_its_overridden_label_metrics() {
        let mut scene = Scene::new(Size::new(200.0, 80.0));
        let rect = Rect::new(Point::new(10.0, 10.0), Size::new(100.0, 34.0));
        let mut theme = WgpuTheme::default();
        theme.tokens.spacing.button_label_sm = Some(crate::theme::FontMetrics {
            font_size_px: 17.0,
            line_height_px: 23.0,
        });
        for size in [ButtonSize::Sm, ButtonSize::Default] {
            button(
                &mut scene,
                rect,
                "OK",
                ButtonVariant::Default,
                size,
                ButtonState::Idle,
                false,
                false,
                &theme,
                false,
            );
        }
        let labels: Vec<_> = scene
            .primitives
            .iter()
            .filter_map(|p| match p {
                Primitive::Text(text) => Some((text.style.font_size_px, text.rect.size.height)),
                _ => None,
            })
            .collect();
        assert_eq!(labels, [(17.0, 23.0), (14.0, 20.0)]);
    }

    #[test]
    fn button_emits_different_fills_for_idle_and_active() {
        let theme = WgpuTheme::default();
        let mut idle_scene = Scene::new(Size::new(200.0, 80.0));
        let mut active_scene = Scene::new(Size::new(200.0, 80.0));
        button(
            &mut idle_scene,
            Rect::new(Point::new(10.0, 10.0), Size::new(60.0, 40.0)),
            "Sel",
            ButtonVariant::Default,
            ButtonSize::Default,
            ButtonState::Idle,
            false,
            false,
            &theme,
            false,
        );
        button(
            &mut active_scene,
            Rect::new(Point::new(10.0, 10.0), Size::new(60.0, 40.0)),
            "Sel",
            ButtonVariant::Default,
            ButtonSize::Default,
            ButtonState::Active,
            false,
            false,
            &theme,
            false,
        );
        let idle_fill = first_fill(&idle_scene).expect("idle chrome");
        let active_fill = first_fill(&active_scene).expect("active chrome");
        assert_ne!(idle_fill, active_fill);
    }

    #[cfg(not(feature = "slug"))]
    #[test]
    fn button_emits_a_triangulated_quad_with_border_when_slug_is_off() {
        let theme = WgpuTheme::default();
        let mut scene = Scene::new(Size::new(200.0, 80.0));
        button(
            &mut scene,
            Rect::new(Point::new(10.0, 10.0), Size::new(60.0, 40.0)),
            "Go",
            ButtonVariant::Default,
            ButtonSize::Default,
            ButtonState::Idle,
            false,
            false,
            &theme,
            false,
        );
        let quad = scene
            .primitives
            .iter()
            .find_map(|p| match p {
                Primitive::Quad(q) => Some(q),
                _ => None,
            })
            .expect("slug-off button must emit the triangulated Quad chrome");
        assert!(quad.stroke.is_some(), "button chrome must carry a border");
    }

    #[cfg(feature = "slug")]
    #[test]
    fn button_emits_a_vector_path_fill_and_stroke_when_slug_is_on() {
        let theme = WgpuTheme::default();
        let mut scene = Scene::new(Size::new(200.0, 80.0));
        button(
            &mut scene,
            Rect::new(Point::new(10.0, 10.0), Size::new(60.0, 40.0)),
            "Go",
            ButtonVariant::Default,
            ButtonSize::Default,
            ButtonState::Idle,
            false,
            false,
            &theme,
            false,
        );
        let vector_paths: Vec<_> = scene
            .primitives
            .iter()
            .filter_map(|p| match p {
                Primitive::VectorPath(v) => Some(v),
                _ => None,
            })
            .collect();
        assert!(
            vector_paths.iter().any(|v| v.fill_color.is_some()),
            "button fill must ride a vector path"
        );
        assert!(
            vector_paths.iter().any(|v| v.stroke.is_some()),
            "button border must ride a vector path"
        );
        assert!(
            !scene
                .primitives
                .iter()
                .any(|p| matches!(p, Primitive::Quad(_))),
            "slug-on button must not also emit the triangulated Quad chrome"
        );
    }

    /// #213 Codex round 1: the border's *expanded* stroke (centreline ±
    /// half its width) must stay entirely within the button's layout/hit
    /// rect, matching the triangulated tessellator — never bleed outside it.
    #[cfg(feature = "slug")]
    #[test]
    fn button_vector_border_outer_edge_stays_within_rect() {
        let theme = WgpuTheme::default();
        let style = theme.button_style(ButtonVariant::Default, ButtonSize::Default);
        let rect = Rect::new(Point::new(10.0, 10.0), Size::new(60.0, 40.0));
        let mut scene = Scene::new(Size::new(200.0, 80.0));
        button_with(
            &mut scene,
            rect,
            "",
            ButtonState::Idle,
            false,
            false,
            &style,
            false,
        );

        let border = scene
            .primitives
            .iter()
            .find_map(|p| match p {
                Primitive::VectorPath(v) if v.stroke.is_some() => Some(v),
                _ => None,
            })
            .expect("button must emit a stroke-only VectorPath for its border");
        let stroke = border.stroke.as_ref().expect("checked above");
        let half = stroke.width_px * 0.5;
        let [ox, oy] = border.origin_px;
        let bounds = border.path.bounds;

        // Screen-space outer envelope of the expanded stroke, using this
        // module's y-up-local -> y-down-screen placement (`screen_x = ox +
        // local_x`, `screen_y = oy - local_y`): the centreline's local bounds,
        // widened by half the stroke width on every side.
        let outer_min_x = ox + bounds.min.x - half;
        let outer_max_x = ox + bounds.max.x + half;
        let outer_min_y = oy - bounds.max.y - half;
        let outer_max_y = oy - bounds.min.y + half;

        let eps = 1e-4;
        assert!(
            outer_min_x >= rect.origin.x - eps,
            "border must not extend left of rect: {outer_min_x} < {}",
            rect.origin.x
        );
        assert!(
            outer_max_x <= rect.origin.x + rect.size.width + eps,
            "border must not extend right of rect: {outer_max_x} > {}",
            rect.origin.x + rect.size.width
        );
        assert!(
            outer_min_y >= rect.origin.y - eps,
            "border must not extend above rect: {outer_min_y} < {}",
            rect.origin.y
        );
        assert!(
            outer_max_y <= rect.origin.y + rect.size.height + eps,
            "border must not extend below rect: {outer_max_y} > {}",
            rect.origin.y + rect.size.height
        );
    }

    #[cfg(feature = "slug")]
    #[test]
    fn rounded_rect_path_is_a_single_closed_contour() {
        let path = rounded_rect_path(Size::new(60.0, 40.0), 8.0);
        assert!(matches!(
            path.commands.first(),
            Some(PathCommand::MoveTo(_))
        ));
        assert!(matches!(path.commands.last(), Some(PathCommand::Close)));
        assert_eq!(
            path.commands
                .iter()
                .filter(|c| matches!(c, PathCommand::QuadTo { .. }))
                .count(),
            4,
            "one quadratic arc per corner"
        );
    }

    #[cfg(feature = "slug")]
    #[test]
    fn rounded_rect_path_clamps_radius_to_half_the_shorter_side() {
        // Shorter side is 4.0 (height); an oversized 100.0 radius clamps to 2.0.
        let path = rounded_rect_path(Size::new(10.0, 4.0), 100.0);
        match path.commands.first() {
            Some(PathCommand::MoveTo(p)) => assert_eq!(p.x, 2.0),
            other => panic!("expected MoveTo as the first command, got {other:?}"),
        }
    }

    fn small_rect() -> Rect {
        Rect::new(Point::new(10.0, 10.0), Size::new(60.0, 40.0))
    }

    /// Acceptance: all three variants (primary = `Default`, ghost, icon-sized)
    /// render and each resolves an independent fill via theme tokens (#186).
    #[test]
    fn primary_ghost_and_icon_variants_resolve_distinct_idle_fills() {
        let theme = WgpuTheme::default();
        let primary = theme.button_style(ButtonVariant::Default, ButtonSize::Default);
        let ghost = theme.button_style(ButtonVariant::Ghost, ButtonSize::Default);
        let icon = theme.button_style(ButtonVariant::Default, ButtonSize::Icon);

        assert_ne!(
            primary.idle_fill, ghost.idle_fill,
            "primary and ghost must resolve to different idle fills"
        );
        // Icon shares Default's color tokens (only the size axis differs) —
        // independence here means its own geometry (corner radius), not fill.
        assert_ne!(
            primary.corner_radius, icon.corner_radius,
            "icon size must resolve its own corner radius independent of Default size"
        );

        let mut scene = Scene::new(Size::new(200.0, 80.0));
        for (variant, size) in [
            (ButtonVariant::Default, ButtonSize::Default),
            (ButtonVariant::Ghost, ButtonSize::Default),
            (ButtonVariant::Default, ButtonSize::Icon),
        ] {
            button(
                &mut scene,
                small_rect(),
                "",
                variant,
                size,
                ButtonState::Idle,
                false,
                false,
                &theme,
                false,
            );
        }
        assert!(
            !scene.primitives.is_empty(),
            "all three variants must emit chrome"
        );
    }

    #[test]
    fn disabled_button_dims_fill_and_label_and_returns_no_hit_rect() {
        let theme = WgpuTheme::default();
        let mut enabled_scene = Scene::new(Size::new(200.0, 80.0));
        let mut disabled_scene = Scene::new(Size::new(200.0, 80.0));
        let rect = small_rect();

        let enabled = button(
            &mut enabled_scene,
            rect,
            "Go",
            ButtonVariant::Default,
            ButtonSize::Default,
            ButtonState::Idle,
            false,
            false,
            &theme,
            false,
        );
        let disabled = button(
            &mut disabled_scene,
            rect,
            "Go",
            ButtonVariant::Default,
            ButtonSize::Default,
            ButtonState::Idle,
            true,
            false,
            &theme,
            false,
        );

        assert_ne!(
            first_fill(&enabled_scene),
            first_fill(&disabled_scene),
            "a disabled button must be visually distinct from an enabled one"
        );
        assert!(
            enabled.hit_rect.is_some(),
            "an enabled button must expose a hit rect"
        );
        assert!(
            disabled.hit_rect.is_none(),
            "a disabled button must expose no hit rect, so a caller that \
             only registers `Some` hit rects can never fire its action"
        );
    }

    /// #506 review round 4: CSS `opacity-50` renders the (opaque) element
    /// once, then blends that single rendered result toward whatever's
    /// really behind it by one factor, in sRGB space — not an independent
    /// alpha multiply fed into this renderer's own linear-light blend
    /// (ADR 0006), the pre-#506 `DISABLED_ALPHA_FACTOR` behavior, which
    /// reads far more washed-out than shadcn's real composite. `color`
    /// here is already fully opaque, so `disabled_dim` must land its
    /// result (now itself fully opaque, not a further alpha to blend) on
    /// a flat 50%-opacity sRGB-space lerp of `color` toward `backdrop`,
    /// and must land closer to that target than the old raw multiply did.
    /// `BlendSpace::SrgbDirect` here because this is explicitly modeling
    /// "the look shadcn/a browser actually produces," not this renderer's
    /// own native paint pipeline (#506 review round 8 — see `BlendSpace`'s
    /// own doc for why that's a real, separate choice now).
    #[test]
    fn disabled_dim_matches_shadcn_opacity_50_srgb_composite_better_than_raw_multiply() {
        use crate::types::{linear_to_srgb, srgb_to_linear};

        let label = Color::from_srgb(0.92, 0.92, 0.92);
        let backdrop = Color::from_srgb(0.12, 0.12, 0.12);

        // shadcn's real target: a flat 50%-opacity sRGB-space composite of
        // the label over its backdrop — the look `disabled:opacity-50`
        // actually produces in a browser.
        let target_srgb = label.r * 0.5 + backdrop.r * 0.5;

        let dimmed = disabled_dim(label, backdrop, backdrop, BlendSpace::SrgbDirect);

        // The pre-#506 behavior: `DISABLED_ALPHA_FACTOR` fed straight into
        // this renderer's own linear blend, uncorrected (and, unlike the
        // new `disabled_dim`, left translucent for the renderer to
        // composite further at paint time).
        let fg_linear = srgb_to_linear(label.r);
        let bg_linear = srgb_to_linear(backdrop.r);
        let naive_srgb = linear_to_srgb(
            fg_linear * DISABLED_ALPHA_FACTOR + bg_linear * (1.0 - DISABLED_ALPHA_FACTOR),
        );

        assert_eq!(
            dimmed.a, 1.0,
            "disabled_dim now returns an already-resolved, fully opaque color — the \
             dimming is baked into (r, g, b), not left as an alpha for the renderer to \
             blend further"
        );
        assert!(
            (dimmed.r - target_srgb).abs() < 0.02,
            "disabled_dim should land on shadcn's opacity-50 sRGB target ({target_srgb}), \
             got {}",
            dimmed.r
        );
        assert!(
            (dimmed.r - target_srgb).abs() < (naive_srgb - target_srgb).abs(),
            "disabled_dim must land closer to shadcn's opacity-50 look than the raw \
             DISABLED_ALPHA_FACTOR multiply did: corrected={}, naive={naive_srgb}, \
             target={target_srgb}",
            dimmed.r
        );
    }

    /// #506 review round 4/5/8: CSS group opacity renders the fill, border,
    /// and label *as if each were already fully opaque*, then blends each
    /// of those already-rendered appearances toward the real backdrop by
    /// ONE factor — not independently-corrected layers composited
    /// afterwards (rounds 1-4's own approach, each of which a review
    /// calculated a real, visible mismatch for). The fill paints directly
    /// on the backdrop; the border and label paint on top of the *fill*
    /// (round 4's own bug: resolving the border against the backdrop
    /// directly). This independently recomputes that group-opacity target
    /// from first principles (not by calling `disabled_dim`/`composite_over`
    /// under test) for `Outline`'s fill — whose idle alpha is translucent
    /// enough (~0.007 in the default dark theme) that treating its raw
    /// `(r, g, b)` as already-opaque, the way a naive per-layer dim
    /// would, lands nowhere near the real target — and checks the actual
    /// painted fill/stroke/label colors against it. This exercises
    /// `button_with`'s own context-free path, which bakes in
    /// `BlendSpace::Linear` (round 8: this renderer's native GPU blend,
    /// not sRGB — round 7's "unconditionally sRGB" claim was wrong for
    /// native), so the independently-derived target below blends in
    /// `Linear` too, via the same `blend_channel` primitive
    /// `composite_over`/`disabled_dim` use internally.
    #[test]
    fn disabled_dim_matches_group_opacity_from_first_principles() {
        let theme = WgpuTheme::dark();
        let style = theme.button_style(ButtonVariant::Outline, ButtonSize::Default);
        let backdrop = style.disabled_backdrop.with_alpha(1.0);
        let k = 0.5_f32;
        let space = BlendSpace::Linear;

        // Independently-derived ground truth (not via `disabled_dim`/
        // `composite_over`): resolve `color`'s real, fully-opaque
        // rendered appearance over `painted_over`, then lerp that
        // appearance toward `backdrop` by `k`, both in `space`.
        let group_target = |color: Color, painted_over: Color| -> Color {
            let visible = Color::from_srgb(
                blend_channel(color.r, color.a, painted_over.r, 1.0, 1.0, space),
                blend_channel(color.g, color.a, painted_over.g, 1.0, 1.0, space),
                blend_channel(color.b, color.a, painted_over.b, 1.0, 1.0, space),
            );
            // Final group-opacity lerp: always direct sRGB (#506 review
            // round 10), regardless of `space` — a document-level CSS
            // semantic, not this pipeline's own internal blend.
            Color::from_srgb(
                blend_channel(visible.r, k, backdrop.r, 1.0, 1.0, BlendSpace::SrgbDirect),
                blend_channel(visible.g, k, backdrop.g, 1.0, 1.0, BlendSpace::SrgbDirect),
                blend_channel(visible.b, k, backdrop.b, 1.0, 1.0, BlendSpace::SrgbDirect),
            )
        };

        // Sanity: `Outline`'s idle fill must actually be translucent
        // enough that treating its raw `(r, g, b)` as opaque would miss
        // badly, or this test can't distinguish the fix from that bug.
        assert!(
            style.idle_fill.a < 0.1,
            "sanity: Outline's idle fill must be near-transparent for this test to \
             exercise the group-opacity resolution, got alpha {}",
            style.idle_fill.a
        );

        // The fill paints directly on `backdrop`; the visible, fully-
        // opaque appearance that composite takes is what the border and
        // label actually paint on top of, independently of `group_target`.
        let visible_fill = {
            Color::from_srgb(
                blend_channel(
                    style.idle_fill.r,
                    style.idle_fill.a,
                    backdrop.r,
                    1.0,
                    1.0,
                    space,
                ),
                blend_channel(
                    style.idle_fill.g,
                    style.idle_fill.a,
                    backdrop.g,
                    1.0,
                    1.0,
                    space,
                ),
                blend_channel(
                    style.idle_fill.b,
                    style.idle_fill.a,
                    backdrop.b,
                    1.0,
                    1.0,
                    space,
                ),
            )
        };

        let fill_target = group_target(style.idle_fill, backdrop);
        let stroke_target = group_target(style.idle_stroke, visible_fill);
        let label_target = group_target(style.idle_label, visible_fill);

        let mut scene = Scene::new(Size::new(200.0, 80.0));
        button_with(
            &mut scene,
            small_rect(),
            "Cancel",
            ButtonState::Idle,
            true,
            false,
            &style,
            false,
        );
        let painted_fill = first_fill(&scene).expect("a disabled button must still paint a fill");
        let painted_stroke =
            first_stroke_color(&scene).expect("disabled Outline must still paint a visible border");
        let painted_label_color = scene
            .primitives
            .iter()
            .find_map(|p| match p {
                Primitive::Text(t) => Some(t.style.color),
                _ => None,
            })
            .expect("disabled button must still paint a label");

        assert!(
            (painted_fill.r - fill_target.r).abs() < 0.02
                && (painted_fill.a - 1.0).abs() < f32::EPSILON,
            "the painted disabled fill ({painted_fill:?}) must match the \
             independently-derived group-opacity target ({fill_target:?})"
        );
        assert!(
            (painted_stroke.r - stroke_target.r).abs() < 0.02
                && (painted_stroke.a - 1.0).abs() < f32::EPSILON,
            "the painted disabled border ({painted_stroke:?}) must match the \
             independently-derived group-opacity target ({stroke_target:?}), resolved \
             against the fill it actually paints over, not the backdrop directly"
        );
        assert!(
            (painted_label_color.r - label_target.r).abs() < 0.02
                && (painted_label_color.a - 1.0).abs() < f32::EPSILON,
            "the painted disabled label ({painted_label_color:?}) must match the \
             independently-derived group-opacity target ({label_target:?})"
        );
    }

    /// #506 review round 7: shadcn's real Default button has no border in
    /// any state (`.btn.parity-btn { border: none; ... }` in
    /// `examples/shadcn-parity/mikui.css`, with only `.btn-outline` adding
    /// one) — `WgpuTheme::button_style`'s `idle_stroke`/`active_stroke` for
    /// `ButtonVariant::Default` are now `Color::TRANSPARENT`, not a
    /// ring/border-colored swatch. `render_button`/`emit_chrome` always
    /// construct a `Stroke` primitive regardless of variant (relying on its
    /// color's own alpha to make it invisible, not skipping the draw), so
    /// "no border" means the painted stroke color's alpha is 0 — checked
    /// here for idle, active (hover/press), and disabled, since
    /// `disabled_dim` must also leave a fully-transparent layer transparent
    /// (its own documented invariant, exercised separately below for
    /// `Link`).
    #[test]
    fn button_style_default_variant_paints_no_visible_border_in_any_state() {
        let theme = WgpuTheme::default();
        let style = theme.button_style(ButtonVariant::Default, ButtonSize::Default);

        for (state, disabled, state_desc) in [
            (ButtonState::Idle, false, "idle"),
            (ButtonState::Active, false, "active"),
            (ButtonState::Idle, true, "disabled"),
        ] {
            let mut scene = Scene::new(Size::new(200.0, 80.0));
            button_with(
                &mut scene,
                small_rect(),
                "Save",
                state,
                disabled,
                false,
                &style,
                false,
            );
            let painted_stroke =
                first_stroke_color(&scene).expect("Default must still paint a stroke primitive");
            assert_eq!(
                painted_stroke.a, 0.0,
                "Default's {state_desc} border must be fully transparent \
                 (shadcn's real Default has no border at all), got {painted_stroke:?}"
            );
        }
    }

    /// #506 review round 8 (corrects round 7's "always sRGB" claim, which
    /// was wrong for native): `composite_over` must blend in whichever
    /// `BlendSpace` it's asked for — `SrgbDirect` landing on a direct
    /// sRGB-space lerp (CSS/browser alpha compositing, never linearized),
    /// `Linear` landing on this renderer's own physically-correct
    /// linear-light GPU blend (ADR 0006) — and the two must genuinely
    /// disagree for a translucent `fg`, or this test can't tell a real bug
    /// (the wrong space picked for a given pipeline) from a no-op. A fully
    /// opaque `fg` can't distinguish them at all (alpha=1 makes the
    /// backdrop irrelevant and the sRGB<->linear round-trip is its own
    /// inverse at both channel endpoints) — exactly why the round-6/7
    /// ground-truth checks against `WgpuTheme::default()`'s fully-opaque
    /// `primary`/`primary_foreground` never actually exercised this
    /// function; `fg` here is deliberately 50%-translucent, the same
    /// translucency class as `Outline`'s idle fill in the tests above.
    #[test]
    fn composite_over_respects_the_requested_blend_space() {
        let white_half = Color::from_srgb_a(1.0, 1.0, 1.0, 0.5);
        let black = Color::from_srgb(0.0, 0.0, 0.0);

        let srgb_result = composite_over(white_half, black, BlendSpace::SrgbDirect);
        let direct_srgb = 1.0 * 0.5 + 0.0 * 0.5;
        assert!(
            (srgb_result.r - direct_srgb).abs() < 1.0 / 255.0,
            "composite_over(white@0.5, black, SrgbDirect) must land on the direct \
             sRGB-space lerp (~{}/255), got {} ({}/255)",
            direct_srgb * 255.0,
            srgb_result.r,
            srgb_result.r * 255.0
        );

        let linear_result = composite_over(white_half, black, BlendSpace::Linear);
        let fg_linear = crate::types::srgb_to_linear(1.0);
        let bg_linear = crate::types::srgb_to_linear(0.0);
        let linear_target = crate::types::linear_to_srgb(fg_linear * 0.5 + bg_linear * 0.5);
        assert!(
            (linear_result.r - linear_target).abs() < 1.0 / 255.0,
            "composite_over(white@0.5, black, Linear) must land on the physically-correct \
             linear-light lerp (~{}/255, the #506 review round 8 ground truth: a 50%-\
             opaque white layer over black actually displays at ~188/255 on a pipeline \
             that blends in linear light), got {} ({}/255)",
            linear_target * 255.0,
            linear_result.r,
            linear_result.r * 255.0
        );

        assert!(
            (srgb_result.r - linear_result.r).abs() > 0.1,
            "sanity: SrgbDirect ({}) and Linear ({}) must genuinely disagree for a \
             translucent fg, or this test can't tell a wrong-space bug from a no-op",
            srgb_result.r,
            linear_result.r
        );
    }

    /// #506 review round 10: `disabled_dim`'s FINAL 50% group-opacity lerp
    /// always runs in direct sRGB, even on the native `Linear` pipeline —
    /// unlike `composite_over` itself (tested just above), which genuinely
    /// does follow `space`. An opaque black layer on an opaque white
    /// backdrop must land on CSS `opacity: 0.5`'s real result (~128/255,
    /// direct sRGB), not native's own linear-light round-trip (~188/255) —
    /// round 8's mistake was applying the per-pipeline space to this step
    /// too, when it's a document-level CSS semantic, not an internal GPU
    /// blend.
    #[test]
    fn disabled_dim_final_lerp_is_always_srgb_direct_even_on_the_native_linear_pipeline() {
        let black = Color::from_srgb(0.0, 0.0, 0.0);
        let white = Color::from_srgb(1.0, 1.0, 1.0);

        let dimmed = disabled_dim(black, white, white, BlendSpace::Linear);

        let srgb_direct_target = 0.0 * 0.5 + 1.0 * 0.5;
        assert!(
            (dimmed.r * 255.0 - srgb_direct_target * 255.0).abs() < 1.0,
            "disabled_dim(black, white, white, Linear) must land on CSS opacity:0.5's \
             real result (~{}/255), got {} ({}/255)",
            srgb_direct_target * 255.0,
            dimmed.r,
            dimmed.r * 255.0
        );

        let wrong_linear_roundtrip = {
            let fg_l = crate::types::srgb_to_linear(0.0);
            let bg_l = crate::types::srgb_to_linear(1.0);
            crate::types::linear_to_srgb(fg_l * 0.5 + bg_l * 0.5)
        };
        assert!(
            (dimmed.r - wrong_linear_roundtrip).abs() > 0.1,
            "sanity: the direct-sRGB target and the wrong linear round-trip (round 8's \
             bug, ~{}/255) must differ enough for a 1/255 tolerance to tell them apart",
            wrong_linear_roundtrip * 255.0
        );
    }

    /// #506 review round 4: a layer that's fully transparent by design
    /// (`Link`'s borderless fill/stroke) must stay fully transparent when
    /// disabled — group opacity on an invisible layer is still invisible
    /// (0 * k == 0). Painting it as an opaque `disabled_backdrop`-colored
    /// rect instead would be a visible regression (a solid swatch behind
    /// a `Link` button that was never there enabled).
    #[test]
    fn disabled_dim_keeps_a_fully_transparent_layer_transparent() {
        let theme = WgpuTheme::default();
        let style = theme.button_style(ButtonVariant::Link, ButtonSize::Default);
        assert_eq!(
            style.idle_fill.a, 0.0,
            "sanity: Link's idle fill is fully transparent"
        );

        let dimmed = disabled_dim(
            style.idle_fill,
            style.disabled_backdrop,
            style.disabled_backdrop,
            BlendSpace::Linear,
        );
        assert_eq!(
            dimmed.a, 0.0,
            "a fully transparent layer must stay fully transparent once dimmed, not \
             become an opaque backdrop-colored rect"
        );
    }

    #[test]
    fn hit_rect_meets_the_minimum_touch_target_even_for_a_small_visual_rect() {
        let theme = WgpuTheme::default();
        let mut scene = Scene::new(Size::new(200.0, 80.0));
        // A compact icon-sized button, well under the 44px floor.
        let rect = Rect::new(Point::new(10.0, 10.0), Size::new(20.0, 20.0));
        let regions = button(
            &mut scene,
            rect,
            "",
            ButtonVariant::Ghost,
            ButtonSize::Icon,
            ButtonState::Idle,
            false,
            false,
            &theme,
            false,
        );

        let hit_rect = regions.hit_rect.expect("enabled button has a hit rect");
        assert_eq!(regions.visual_rect, rect, "the painted rect is unchanged");
        assert!(hit_rect.size.width >= MIN_TOUCH_TARGET_PX);
        assert!(hit_rect.size.height >= MIN_TOUCH_TARGET_PX);
        // Expansion is centered on the visual rect.
        let visual_center_x = rect.origin.x + rect.size.width * 0.5;
        let hit_center_x = hit_rect.origin.x + hit_rect.size.width * 0.5;
        assert!((visual_center_x - hit_center_x).abs() < 1e-4);
    }

    #[test]
    fn hit_rect_is_unchanged_when_the_visual_rect_already_meets_the_touch_target() {
        let theme = WgpuTheme::default();
        let mut scene = Scene::new(Size::new(200.0, 80.0));
        let rect = Rect::new(Point::new(10.0, 10.0), Size::new(120.0, 48.0));
        let regions = button(
            &mut scene,
            rect,
            "Go",
            ButtonVariant::Default,
            ButtonSize::Default,
            ButtonState::Idle,
            false,
            false,
            &theme,
            false,
        );
        assert_eq!(regions.hit_rect, Some(rect));
    }

    /// Acceptance: a focus ring appears only when `focused` is explicitly
    /// set — never implicitly from hover, since this module has no hover
    /// concept at all; `focused` is the sole signal (#186).
    #[test]
    fn focus_ring_only_renders_when_focused_is_true() {
        let theme = WgpuTheme::default();
        let rect = small_rect();

        let mut unfocused_scene = Scene::new(Size::new(200.0, 80.0));
        button(
            &mut unfocused_scene,
            rect,
            "Go",
            ButtonVariant::Default,
            ButtonSize::Default,
            ButtonState::Idle,
            false,
            false,
            &theme,
            false,
        );
        let mut focused_scene = Scene::new(Size::new(200.0, 80.0));
        button(
            &mut focused_scene,
            rect,
            "Go",
            ButtonVariant::Default,
            ButtonSize::Default,
            ButtonState::Idle,
            false,
            true,
            &theme,
            false,
        );

        fn quad_count(scene: &Scene) -> usize {
            scene
                .primitives
                .iter()
                .filter(|p| matches!(p, Primitive::Quad(_)))
                .count()
        }
        assert_eq!(
            quad_count(&focused_scene),
            quad_count(&unfocused_scene) + 1,
            "a focused button must emit exactly one extra Quad for the ring"
        );

        let ring = focused_scene
            .primitives
            .iter()
            .find_map(|p| match p {
                Primitive::Quad(q) if q.rect != rect => Some(q),
                _ => None,
            })
            .expect("focused button must emit a ring Quad outside its own rect");
        assert!(
            ring.rect.origin.x < rect.origin.x && ring.rect.origin.y < rect.origin.y,
            "the ring must be outset from the button, not drawn on top of it"
        );
        // The ring Quad's own `rect` is its *outer* edge (a `Quad` stroke
        // draws inward from its own `rect`, never centred on it — see
        // `emit_focus_ring`'s doc comment) — so the ring's *inner* edge,
        // `width` inside that outer `rect`, must land exactly on the
        // button's own edge (#480: shadcn's flush `ring-[3px]` box-shadow
        // convention, no `outline-offset`-style gap).
        let stroke = ring.stroke.expect("ring quad must carry a stroke");
        let ring_inner_left = ring.rect.origin.x + stroke.width;
        assert!(
            (ring_inner_left - rect.origin.x).abs() < 1e-4,
            "ring's inner edge must sit flush with the button's own edge: \
             got {ring_inner_left}, expected {}",
            rect.origin.x
        );
        assert_eq!(
            stroke.width, FOCUS_RING_HALO_WIDTH_PX,
            "ring must be 3px wide (#480)"
        );
        let style = theme.button_style(ButtonVariant::Default, ButtonSize::Default);
        assert_eq!(
            stroke.color,
            style.focus_ring_color.multiply_alpha(FOCUS_RING_HALO_ALPHA),
            "ring color must be the theme's focus_ring_color at the shadcn \
             `ring/50` halo alpha, not full opacity (#480)"
        );
        assert_eq!(ring.fill, Color::TRANSPARENT, "the ring must not fill");
        assert!(ring.stroke.is_some(), "the ring must stroke");
    }

    // ---- #533: border-carrying variants' disabled bake must mirror ----
    // ---- `quad_color`'s real in-shader blend space, not the per-target ----
    // ---- cross-draw space -------------------------------------------------

    /// Core regression: on the browser/`SrgbDirect` path, a border-carrying
    /// variant's stroke-over-fill composite happens inside `quad_color`'s
    /// own single fragment invocation (non-`slug`'s combined fill+stroke
    /// `Quad`) — always linear-light, on every target — so it must stay
    /// linear here too, even though `SrgbDirect` is correctly what the
    /// *backdrop* composite (a separate, later GPU blend) uses. Before
    /// #533, `disabled_dim(stroke, visible_fill, backdrop, SrgbDirect)` ran
    /// BOTH steps in `SrgbDirect`, landing on the wrong byte value whenever
    /// fill and/or stroke carry their own alpha (shadcn's `Outline` idle
    /// fill, and its dark-mode `idle_stroke`, both do).
    #[test]
    fn disabled_stroke_color_keeps_the_in_shader_border_mix_linear_on_the_srgb_direct_path() {
        let fill = Color::from_srgb(0.2, 0.2, 0.2).with_alpha(0.4);
        let stroke = Color::from_srgb(0.9, 0.9, 0.9).with_alpha(0.6);
        let backdrop = Color::from_srgb(1.0, 1.0, 1.0);

        let visible_fill_srgb = composite_over(fill, backdrop, BlendSpace::SrgbDirect);
        let fixed = disabled_stroke_color(
            stroke,
            fill,
            visible_fill_srgb,
            backdrop,
            BlendSpace::SrgbDirect,
            StrokeDrawShape::Combined,
        );

        // The pre-#533 formula: the in-shader mix ran in `SrgbDirect` too.
        let buggy = disabled_dim(stroke, visible_fill_srgb, backdrop, BlendSpace::SrgbDirect);
        assert_ne!(
            fixed.r, buggy.r,
            "a translucent border/fill pair must resolve differently once \
             the in-shader mix is pinned to linear light, independent of \
             the backdrop blend's own `SrgbDirect` space"
        );

        // Mirror `quad_color`'s real math by hand (`ui_triangles.wgsl`
        // lines ~140-148): linear-light, premultiplied, general alpha on
        // both inputs, THEN composited over `backdrop` in `SrgbDirect` —
        // the real cross-draw blend space for this target — and finally
        // the group-opacity 50% lerp toward `backdrop`, also `SrgbDirect`.
        let stroke_lin_pm = srgb_to_linear(stroke.r) * stroke.a;
        let fill_lin_pm = srgb_to_linear(fill.r) * fill.a;
        let combined_a = stroke.a + fill.a * (1.0 - stroke.a);
        let combined_lin_pm = stroke_lin_pm + fill_lin_pm * (1.0 - stroke.a);
        let in_shader_srgb = linear_to_srgb(combined_lin_pm / combined_a);
        let over_backdrop = in_shader_srgb * combined_a + backdrop.r * (1.0 - combined_a);
        let expected = over_backdrop * 0.5 + backdrop.r * 0.5;

        assert!(
            (fixed.r - expected).abs() < 1e-5,
            "expected {expected}, got {}",
            fixed.r
        );
    }

    /// Sanity: for the common fully-opaque fill+stroke case (e.g. a plain
    /// `Default` variant's border, if it had one), the #533 formula must
    /// reduce to exactly the pre-#533 result — no behavior change where
    /// nothing was wrong. Guards against the fix itself introducing a
    /// regression for the non-translucent case every existing theme token
    /// outside `Outline`/dark-mode `--border` actually uses.
    #[test]
    fn disabled_stroke_color_matches_the_pre_533_formula_when_fill_and_stroke_are_opaque() {
        let fill = Color::from_srgb(0.1, 0.1, 0.1);
        let stroke = Color::from_srgb(0.8, 0.8, 0.8);
        let backdrop = Color::from_srgb(1.0, 1.0, 1.0);

        for space in [BlendSpace::Linear, BlendSpace::SrgbDirect] {
            let visible_fill = composite_over(fill, backdrop, space);
            let fixed = disabled_stroke_color(
                stroke,
                fill,
                visible_fill,
                backdrop,
                space,
                StrokeDrawShape::Combined,
            );
            let pre_533 = disabled_dim(stroke, visible_fill, backdrop, space);
            assert!(
                (fixed.r - pre_533.r).abs() < 1e-5,
                "opaque fill/stroke must be unaffected by #533's fix under \
                 {space:?}: got {}, expected {}",
                fixed.r,
                pre_533.r
            );
        }
    }

    /// On native (`BlendSpace::Linear`), the in-shader mix (always linear)
    /// and the cross-draw backdrop blend (also linear, every native mode)
    /// coincide — so #533's fix must be a genuine no-op for native
    /// regardless of fill/stroke translucency, confirming the bug was
    /// real only on the browser/`SrgbDirect` path.
    #[test]
    fn disabled_stroke_color_is_a_no_op_for_native_linear_even_when_translucent() {
        let fill = Color::from_srgb(0.2, 0.2, 0.2).with_alpha(0.4);
        let stroke = Color::from_srgb(0.9, 0.9, 0.9).with_alpha(0.6);
        let backdrop = Color::from_srgb(1.0, 1.0, 1.0);

        let visible_fill = composite_over(fill, backdrop, BlendSpace::Linear);
        let fixed = disabled_stroke_color(
            stroke,
            fill,
            visible_fill,
            backdrop,
            BlendSpace::Linear,
            StrokeDrawShape::Combined,
        );
        let pre_533 = disabled_dim(stroke, visible_fill, backdrop, BlendSpace::Linear);

        assert!(
            (fixed.r - pre_533.r).abs() < 1e-5,
            "native's own blend space already matched quad_color's \
             in-shader mix, so #533's fix must not change its output: got \
             {}, expected {}",
            fixed.r,
            pre_533.r
        );
    }
    #[test]
    fn disabled_and_focused_button_with_layer_support_grows_the_layer_rect_to_the_focus_ring() {
        let theme = WgpuTheme::default();
        let style = theme.button_style(ButtonVariant::Default, ButtonSize::Default);
        let rect = small_rect();

        let mut focused_scene = Scene::new(Size::new(200.0, 80.0));
        button_with(
            &mut focused_scene,
            rect,
            "Go",
            ButtonState::Idle,
            true,
            true,
            &style,
            true,
        );
        let push_index = focused_scene
            .primitives
            .iter()
            .position(|p| matches!(p, Primitive::PushLayer(_)))
            .expect("disabled + supports_disabled_layers: true must push a layer");
        let pop_index = focused_scene
            .primitives
            .iter()
            .position(|p| matches!(p, Primitive::PopLayer))
            .expect("a pushed layer must be popped");
        let focused_layer_rect = match &focused_scene.primitives[push_index] {
            Primitive::PushLayer(marker) => marker.rect,
            _ => unreachable!(),
        };
        assert_eq!(
            focused_layer_rect,
            rect.expand(FOCUS_RING_HALO_WIDTH_PX),
            "a disabled+focused button's layer must grow to the focus ring's own \
             outer edge, or the composite step clips the ring away"
        );

        // The documented invariant (`DisabledLayerMarker::rect`'s own doc:
        // "must contain every primitive pushed between the two markers")
        // checked against the REAL emitted ring `Quad`, not a second copy
        // reconstructed from the same `FOCUS_RING_HALO_WIDTH_PX` constant
        // the fix itself uses above — this is what actually catches
        // `emit_focus_ring`'s own geometry drifting from that constant,
        // which the equality assertion above cannot.
        let ring_rect = focused_scene.primitives[push_index..pop_index]
            .iter()
            .find_map(|p| match p {
                Primitive::Quad(q) if q.stroke.is_some() && q.fill == Color::TRANSPARENT => {
                    Some(q.rect)
                }
                _ => None,
            })
            .expect("a focused button's layer must bracket emit_focus_ring's own Quad");
        assert!(
            focused_layer_rect.origin.x <= ring_rect.origin.x
                && focused_layer_rect.origin.y <= ring_rect.origin.y
                && focused_layer_rect.width_end() >= ring_rect.width_end()
                && focused_layer_rect.height_end() >= ring_rect.height_end(),
            "the layer's own rect ({focused_layer_rect:?}) must fully contain the real \
             emitted focus ring's rect ({ring_rect:?}), per DisabledLayerMarker::rect's \
             own documented invariant"
        );

        let mut unfocused_scene = Scene::new(Size::new(200.0, 80.0));
        button_with(
            &mut unfocused_scene,
            rect,
            "Go",
            ButtonState::Idle,
            true,
            false,
            &style,
            true,
        );
        let unfocused_layer_rect = unfocused_scene
            .primitives
            .iter()
            .find_map(|p| match p {
                Primitive::PushLayer(marker) => Some(marker.rect),
                _ => None,
            })
            .expect("disabled + supports_disabled_layers: true must push a layer");
        assert_eq!(
            unfocused_layer_rect, rect,
            "an unfocused disabled button must keep the plain button rect as its \
             layer bounds — no regression to the common (round 12) case"
        );
    }
}
