//! `Shadow` vector-path emission (#279).
//!
//! Extends the Slug-GPU `VectorPath` mechanism (#140/#141/#142 —
//! Button/Card/Dot's rounded-rect fill+border) to `Shadow`, fixing
//! #219/#212's corner-radii bug class at the source: `tessellate_shadow`
//! (`tessellation.rs`) never reads `Shadow::corner_radii` — it always emits
//! a plain expanded rectangle — so a `Shadow` paired with a rounded `Quad`
//! (e.g. `panel`/`glass_panel`/`toast_stack`'s chrome) renders with square
//! corners that visibly poke out past the `Quad`'s own rounded ones.
//!
//! **Scope.** Button, Card, and Dot never push a `Shadow` primitive at all
//! — Card's own module doc is explicit that it has "no shadow" — so this
//! wires into the primitive's actual producers (`panel`/`glass_panel` in
//! `components::panel`, and `toast_stack` in `components::toast`) rather
//! than adding a shadow none of those three atoms ever asked for. Per
//! #140's own precedent for the triangulated lane, `tessellate_shadow`
//! stays byte-identical; this only changes what a `slug`-on call site
//! pushes into the scene, via [`emit_shadow`] (feature-forked below, like
//! `button`/`card`/`dot`'s own chrome helpers).

use crate::types::{Scene, Shadow};

#[cfg(feature = "slug")]
use crate::tessellation::clamp_corner_radii;
#[cfg(feature = "slug")]
use crate::types::{Color, CornerRadii, PlacedVectorPath};
#[cfg(feature = "slug")]
use mikui_vector2d_wgpu::{Bounds, FillRule, PathCommand, Vec2, VectorPath};
#[cfg(feature = "slug")]
use std::sync::Arc;

/// `tessellate_shadow`'s own blur/spread approximation, duplicated here
/// (not shared — `tessellation.rs` keeps it `fn`-local too) so both lanes
/// expand a `Shadow`'s rect by the exact same amount.
#[cfg(feature = "slug")]
fn expand_amount(shadow: &Shadow) -> f32 {
    shadow.spread.max(0.0) + shadow.blur_radius.max(0.0) * 0.35
}

/// Push `shadow`'s chrome into `scene`. Off `slug`, this is exactly
/// `scene.shadow` — the pre-existing, still-`corner_radii`-blind
/// `tessellate_shadow` path, unchanged (#279's scope: this issue doesn't
/// fix the triangulated lane's bug, same as #140 didn't fix triangulated
/// rendering's limitations for `Button`; #481's blur-falloff fix is
/// similarly left to a follow-up for that lane — see this crate's #481
/// PR description).
#[cfg(not(feature = "slug"))]
pub(crate) fn emit_shadow(scene: &mut Scene, shadow: Shadow) {
    scene.shadow(shadow);
}

/// Number of concentric *ring* layers [`emit_shadow`] stacks beyond the
/// `spread` core once `blur_radius` is positive, to approximate a soft
/// falloff (#481) — a [`PlacedVectorPath`] fill is flat, with no per-pixel
/// gradient, so a halo is built the same way a cheap box-blur
/// approximation would: several progressively smaller, identically
/// translucent rings painted on top of each other, each one's own hole
/// stopping exactly at the core's own edge (#481 round 4 — see
/// [`push_shadow_ring_layer`]'s doc for why the core itself is a *separate*,
/// single, un-split layer rather than just the widest ring). Standard
/// `src-over` compositing does the rest — a pixel nearer the shadow's own
/// rect sits inside more of these nested rings (so it reads darker/
/// lighter) than one further out, which sits inside only the widest one or
/// two. 8 is enough steps to read as a soft gradient rather than visible
/// banding at typical card/panel/toast shadow sizes, without the triangle/
/// path-count cost of a much higher count. This is a ceiling, not always
/// the actual count — see [`safe_layer_count`] for when fewer are used
/// instead. `pub(crate)` so [`safe_layer_count`]/[`layer_count_for`] (the
/// seam the call sites that assert an exact path count for an elevated/
/// shadowed component — `card.rs`, `walker.rs`, `card_shadow_vector_gpu.rs`
/// — use) can read the ceiling from here instead of duplicating the
/// literal `8`.
#[cfg(feature = "slug")]
pub(crate) const BLUR_LAYERS: u32 = 8;

/// The per-layer alpha so that `layers` independently painted, fully
/// overlapping layers reconstruct exactly `effective_alpha` wherever every
/// one of them overlaps (the point nearest the shadow's own rect) —
/// solving `1 - (1 - a)^layers == effective_alpha` for `a`, rather than
/// dividing `effective_alpha` by `layers` outright, which would under-shoot
/// (stacked `src-over` alpha compounds, it doesn't sum). This keeps the
/// near-edge intensity exactly what a pre-#481 single flat rect at
/// `effective_alpha` already painted there — `theme.rs`'s `card_shadow`/
/// `shadow` token docs, and #442's three-real-CI-run dark-theme alpha
/// tuning, are calibrated against that exact value and must not need
/// retuning for this fix.
#[cfg(feature = "slug")]
fn layer_alpha(effective_alpha: f32, layers: u32) -> f32 {
    1.0 - (1.0 - effective_alpha).powf(1.0 / layers as f32)
}

/// Minimum per-ring alpha floor (#481 round 3, PR #490 review): the
/// renderer composites into an 8-bit-per-channel target, which rounds
/// every blend step to the nearest `1/255` — `round(255 * (1 - a))` only
/// moves away from an untouched `255` destination once `a` clears roughly
/// `0.5/255`. Splitting the falloff's own `effective_alpha` across
/// [`BLUR_LAYERS`] identically-sized rings can push every single ring's
/// own alpha *below* that threshold even though the total, blended in one
/// step, would have stayed visible — reproduced by the review for
/// `effective_alpha ≈ 0.012` (`color.a: 0.02`): 8 equal rings each round
/// away to nothing, while the same alpha in one step still visibly darkens
/// the pixel. A full `1/255` — a whole unit of this format's own
/// precision, double the bare rounding threshold — is the floor
/// [`safe_layer_count`] holds every chosen ring's own alpha above. Same
/// 8-bit-precision family as #464 (`INTERMEDIATE_FORMAT`'s broader linear
/// precision wall, tracked separately); this floor only stops the
/// falloff's own ring-splitting from quietly erasing an otherwise-visible
/// gradient — the core (#481 round 4) never needed this floor at all,
/// since it's always exactly one un-split layer.
#[cfg(feature = "slug")]
const MIN_LAYER_ALPHA: f32 = 1.0 / 255.0;

/// The largest *ring* count in `1..=max_layers` whose own [`layer_alpha`]
/// still clears [`MIN_LAYER_ALPHA`] — the most gradient steps the falloff
/// beyond the `spread` core can be safely split into before any single
/// step rounds away to nothing on an 8-bit target (see
/// [`MIN_LAYER_ALPHA`]). This only ever governs the falloff: the core
/// itself ([`emit_shadow`]'s own separate, single, un-split layer at the
/// full `effective_alpha`, #481 round 4) is unconditionally exactly what
/// `emit_shadow` shipped before #481 (already calibrated, already proven
/// visible by #430/#442's own CI pixel reads) no matter what this
/// function returns. Always at least `1` ring regardless — a single ring
/// at the full `effective_alpha` can never be fainter than the core's own
/// alpha, so the falloff degrades gracefully (fewer, louder rings) rather
/// than vanishing, even for an `effective_alpha` too faint to split
/// further.
///
/// Solves `1 - (1 - effective_alpha)^(1/n) >= MIN_LAYER_ALPHA` for the
/// largest integer `n`: taking logs of both sides of the rearranged `(1 -
/// effective_alpha)^(1/n) <= 1 - MIN_LAYER_ALPHA` gives `n <= ln(1 -
/// effective_alpha) / ln(1 - MIN_LAYER_ALPHA)` (both logs are negative, so
/// the ratio itself is positive).
#[cfg(feature = "slug")]
fn safe_layer_count(effective_alpha: f32, max_layers: u32) -> u32 {
    if effective_alpha <= 0.0 {
        return 1;
    }
    let n = (1.0 - effective_alpha).ln() / (1.0 - MIN_LAYER_ALPHA).ln();
    (n.floor() as u32).clamp(1, max_layers)
}

/// The number of `VectorPath` primitives [`emit_shadow`] pushes for a
/// shadow with this `color_alpha`/`blur_radius` — mirroring that
/// function's own branching exactly (its one `pub(crate)` seam), so a test
/// asserting an exact path count for an elevated/shadowed component
/// (`card.rs`, `walker.rs`, `card_shadow_vector_gpu.rs`) can compute the
/// right number for whatever `ShadowStyle` it's actually exercising.
/// `blur_radius <= 0.0` is always exactly `1` (the single core layer, no
/// falloff to split). Otherwise it's `1` (the core) plus [`safe_layer_count`]'s
/// own ring count — `BLUR_LAYERS` rings for a loud-enough shadow, fewer
/// (down to `1`) for a faint one [`safe_layer_count`] steps around the
/// 8-bit rounding floor for (#481 round 4 — the core itself no longer
/// needs that floor at all: a single, un-split layer at the full
/// `effective_alpha` is exactly what `blur_radius: 0.0` already painted,
/// never faint enough to round away on its own). `#[cfg(test)]` too: every
/// call site is itself test-only, so an ordinary (non-test) build of this
/// crate never calls it — without `#[cfg(test)]` here, that build would
/// flag it as dead code.
#[cfg(feature = "slug")]
#[cfg(test)]
pub(crate) fn layer_count_for(color_alpha: f32, blur_radius: f32) -> u32 {
    if blur_radius <= 0.0 {
        return 1;
    }
    1 + safe_layer_count(color_alpha * 0.6, BLUR_LAYERS)
}

/// Push one of [`emit_shadow`]'s rounded-rect fill layers: `shadow`'s own
/// rect and `base` (its pre-clamped `corner_radii`) expanded by `amount`,
/// filled at `alpha`. `radii` is clamped against the *original*
/// (un-expanded) rect first — matching how the paired `Quad`'s own radii
/// are clamped against *its* rect — so the grown radius can never exceed
/// half the *expanded* rect's shorter side either: `clamped <=
/// original_dim / 2`, so `clamped + amount <= original_dim / 2 + amount ==
/// expanded_dim / 2` for every layer's own (possibly smaller) `amount`, not
/// just the largest. No second clamp is needed after growing.
#[cfg(feature = "slug")]
fn push_shadow_layer(
    scene: &mut Scene,
    shadow: Shadow,
    base: CornerRadii,
    amount: f32,
    alpha: f32,
) {
    let radii = CornerRadii {
        top_left: base.top_left + amount,
        top_right: base.top_right + amount,
        bottom_right: base.bottom_right + amount,
        bottom_left: base.bottom_left + amount,
    };
    let rect = shadow.rect.expand(amount);
    let w = rect.size.width.max(0.0);
    let h = rect.size.height.max(0.0);

    scene.vector_path(PlacedVectorPath {
        path: Arc::new(rounded_rect_path(w, h, radii)),
        stroke: None,
        // Ignored: `stroke` is `None`, so no stroke paint is ever read.
        stroke_color: Color::rgba(0.0, 0.0, 0.0, 0.0),
        fill_color: Some(shadow.color.with_alpha(alpha)),
        origin_px: [rect.origin.x, rect.origin.y],
        scale_px_per_unit: 1.0,
    });
}

/// Push one of [`emit_shadow`]'s *falloff* layers (#481 round 4): a ring
/// — `shadow`'s rect/`base` radii expanded by `outer_amount`, with a hole
/// punched out matching the same rect/radii expanded by only
/// `hard_amount` (`FillRule::EvenOdd` over two nested, *oppositely*-wound
/// contours — [`ring_rect_path`]/[`reverse_contour`]'s own doc has why,
/// #481 round 7). Unlike
/// [`push_shadow_layer`]'s solid disk, this layer paints *nothing* at any
/// point within `hard_amount` of `shadow.rect` — the `spread` core is
/// [`emit_shadow`]'s own separate, single, un-split layer instead, so
/// stacking `BLUR_LAYERS`-many of *these* rings on top of it can no
/// longer change the core's own composited byte at all, only the falloff
/// beyond it. (Round 4's review found that stacking even loud,
/// comfortably-above-`MIN_LAYER_ALPHA` layers over the core could still
/// round to a *fainter* byte than one single blend would have, against
/// some shipped light-theme backgrounds — a different quantization
/// variant than round 3's low-alpha-on-white case, same underlying cause:
/// sequential 8-bit blend steps don't always reconstruct what one step
/// would have. Removing the core from every ring's own coverage removes
/// the possibility entirely, rather than tuning another threshold for
/// this new configuration.)
#[cfg(feature = "slug")]
fn push_shadow_ring_layer(
    scene: &mut Scene,
    shadow: Shadow,
    base: CornerRadii,
    hard_amount: f32,
    outer_amount: f32,
    alpha: f32,
) {
    let outer_radii = CornerRadii {
        top_left: base.top_left + outer_amount,
        top_right: base.top_right + outer_amount,
        bottom_right: base.bottom_right + outer_amount,
        bottom_left: base.bottom_left + outer_amount,
    };
    let inner_radii = CornerRadii {
        top_left: base.top_left + hard_amount,
        top_right: base.top_right + hard_amount,
        bottom_right: base.bottom_right + hard_amount,
        bottom_left: base.bottom_left + hard_amount,
    };
    let outer_rect = shadow.rect.expand(outer_amount);
    let inner_rect = shadow.rect.expand(hard_amount);
    let outer_w = outer_rect.size.width.max(0.0);
    let outer_h = outer_rect.size.height.max(0.0);
    let inner_w = inner_rect.size.width.max(0.0);
    let inner_h = inner_rect.size.height.max(0.0);
    // The inner contour's offset in the outer contour's own local frame:
    // both rects share `shadow.rect`'s center, so the inner one's
    // top-left sits `outer_amount - hard_amount` right of and below the
    // outer one's — positive on the local `x` axis, negative on the local
    // `y` axis (this path space's own `y` runs negative downward, same
    // convention `rounded_rect_commands` itself uses).
    let inset = outer_amount - hard_amount;

    scene.vector_path(PlacedVectorPath {
        path: Arc::new(ring_rect_path(
            outer_w,
            outer_h,
            outer_radii,
            inset,
            inner_w,
            inner_h,
            inner_radii,
        )),
        stroke: None,
        // Ignored: `stroke` is `None`, so no stroke paint is ever read.
        stroke_color: Color::rgba(0.0, 0.0, 0.0, 0.0),
        fill_color: Some(shadow.color.with_alpha(alpha)),
        origin_px: [outer_rect.origin.x, outer_rect.origin.y],
        scale_px_per_unit: 1.0,
    });
}

/// On `slug`, fill-only [`VectorPath`] rounded rect(s) in place of the
/// triangulated `Shadow` primitive — the same rect expansion
/// [`expand_amount`] the triangulated lane uses, but with `corner_radii`
/// *also* grown by that same amount — the CSS `box-shadow` spec's own
/// spread semantics ("the corner radii of the resulting shape are also
/// increased... by the spread distance, but never made negative"). Growing
/// the radius instead of reusing the `Quad`'s own keeps every corner arc's
/// *center* exactly where the paired `Quad`'s arc center is — only the
/// radius differs — which is what makes the shadow's rounded corner
/// actually track the fill's rounded corner instead of drifting away from
/// it as spread/blur grows. A radius of `0.0` grows too, by the same spec
/// wording (a square box's shadow still gains rounded corners once spread
/// is positive).
///
/// #481: a single rect at the full `expand_amount` painted a hard-edged
/// band with no falloff at all between the shadow's own rect and the outer
/// edge of its expansion. CSS draws the distinction at `blur_radius`: a
/// pure `spread` (`blur_radius: 0.0`) is itself a hard-edged expansion with
/// no blur, so that case still emits exactly the one rect it always did —
/// unchanged, and still what `shadow_vector_gpu.rs`'s `blur_radius: 0.0`
/// fixture pins.
///
/// Once `blur_radius` is positive, [`BLUR_LAYERS`] concentric layers are
/// stacked instead — but **only across the `blur_radius` contribution**,
/// `hard_amount` (`spread` alone) up to `expand_amount` (`spread +
/// blur_radius * 0.35`), never across the full `expand_amount` from zero.
/// Spreading every layer across the *combined* amount (an earlier, buggy
/// cut of this fix did exactly that) would turn `spread` itself into part
/// of the gradient: with a large `spread` and a tiny `blur_radius`, a point
/// deep inside the solid `spread` core — which must read identically
/// whether `blur_radius` is `0.0` or `0.01`, since CSS spread has nothing
/// to do with blur — would suddenly see far *fewer* than `BLUR_LAYERS`
/// layers covering it once blur went from exactly zero to merely small,
/// because every layer's own radius had been diluted down toward
/// `expand_amount / BLUR_LAYERS` regardless of how big `hard_amount` was.
/// Anchoring every ring's radius at `hard_amount` instead keeps every
/// ring's own hole at exactly `hard_amount` for *any* `blur_radius > 0.0`,
/// so a point inside the spread core is never covered by any of them no
/// matter how small the blur is — only points *beyond* `hard_amount` see
/// the ring count (and so the composited alpha) actually vary, which is
/// the gradient CSS says `blur_radius` alone is responsible for.
///
/// #481 round 4 (PR #490 review): the core itself is [`push_shadow_layer`]'s
/// own single, un-split layer at the *full* `effective_alpha` — not one
/// more rounded-rect-disk sharing [`BLUR_LAYERS`]' own gradient alpha the
/// way an earlier cut of this fix had it. Splitting the core's own alpha
/// across multiple overlapping disks (every ring used to be a solid disk,
/// not a ring with a hole) reconstructs the *same* alpha in ideal float
/// math, but the review found this renderer's real, sequential 8-bit
/// blending can still land one byte fainter than a single blend would
/// have, for some shipped light-theme token/background pairs — a
/// different quantization variant than round 3's low-alpha-on-white case
/// (see [`push_shadow_ring_layer`]'s own doc). Giving the core exactly one
/// layer, with every ring's hole stopping at its edge, makes the core's
/// own composited byte identical to what `blur_radius: 0.0` already
/// painted there (same single blend, same alpha, same background) no
/// matter how many rings stack beyond it.
///
/// The ring count is [`safe_layer_count`]'s, not always [`BLUR_LAYERS`] —
/// see that function's own doc for why a faint enough `effective_alpha`
/// gets fewer, larger-alpha rings instead (down to a guaranteed-safe `1`)
/// rather than `BLUR_LAYERS` rings each too faint for this renderer's
/// 8-bit target to register at all. The core itself never needs this
/// floor: a single un-split layer is never fainter than what
/// `blur_radius: 0.0` already shipped.
#[cfg(feature = "slug")]
pub(crate) fn emit_shadow(scene: &mut Scene, shadow: Shadow) {
    let base = clamp_corner_radii(shadow.rect, shadow.corner_radii);
    let effective_alpha = shadow.color.a * 0.6;
    let hard_amount = shadow.spread.max(0.0);

    if shadow.blur_radius <= 0.0 {
        push_shadow_layer(scene, shadow, base, hard_amount, effective_alpha);
        return;
    }

    // The core: one single, un-split layer at the full `effective_alpha`
    // — bit-identical in mechanism to the `blur_radius: 0.0` case above,
    // so every point within `hard_amount` of `shadow.rect` reads exactly
    // what it would have with no blur at all, regardless of how many
    // rings get stacked beyond it below.
    push_shadow_layer(scene, shadow, base, hard_amount, effective_alpha);

    // `expand_amount` is `hard_amount + blur_extent`; subtracting
    // `hard_amount` back out (rather than inlining `blur_radius * 0.35`
    // again here) keeps this the one place that formula is spelled out.
    let blur_extent = expand_amount(&shadow) - hard_amount;
    let layers = safe_layer_count(effective_alpha, BLUR_LAYERS);
    let alpha = layer_alpha(effective_alpha, layers);
    for step in 0..layers {
        let outer_amount = hard_amount + blur_extent * (layers - step) as f32 / layers as f32;
        push_shadow_ring_layer(scene, shadow, base, hard_amount, outer_amount, alpha);
    }
}

/// 4/3 × (√2 − 1): the standard circle-to-cubic-Bézier control-point
/// constant — `components::card`'s own `KAPPA`, duplicated here (that
/// constant is private to `card.rs`) rather than built into a cross-module
/// shared helper, same tradeoff `dot.rs`'s `CIRCLE_KAPPA` already makes.
#[cfg(feature = "slug")]
const KAPPA: f32 = 0.552_284_8;

/// Build a closed rounded-rect contour with one independent radius per
/// corner, in the Slug lane's local path space — `components::card`'s
/// `rounded_rect_contour` convention (origin `(0, 0)` is the rect's screen
/// top-left, `y` runs *negative* downward; see that function's doc for the
/// placement math), generalized from one uniform radius to
/// [`CornerRadii`]'s four independent ones, since `Shadow::corner_radii`
/// (unlike `PanelStyle`/`CardStyle`'s single `corner_radius: f32`) can be
/// asymmetric. Each corner's two tangent points and cubic control points
/// all use that corner's own radius — matching how
/// `tessellation::rounded_rect_boundary` applies `CornerRadii` to the
/// triangulated lane, one radius per corner, not a single shared value.
///
/// `radii` is trusted pre-clamped by the caller (every member
/// `<= half the shorter rect dimension`), so no corner's arc can
/// self-intersect; a `0.0` member degenerates that corner's cubic to a
/// zero-length no-op (a sharp corner), same as `card.rs`'s single-radius
/// case. `offset` shifts every command by a constant — used by
/// [`ring_rect_path`] to place this same contour's shape as the *inner*
/// hole of a different, larger outer contour sharing its local space; a
/// bare [`rounded_rect_path`] always calls this with [`Vec2::ZERO`].
#[cfg(feature = "slug")]
fn rounded_rect_commands(
    width: f32,
    height: f32,
    radii: CornerRadii,
    offset: Vec2,
) -> Vec<PathCommand> {
    let (tl, tr, br, bl) = (
        radii.top_left.max(0.0),
        radii.top_right.max(0.0),
        radii.bottom_right.max(0.0),
        radii.bottom_left.max(0.0),
    );
    let (ktl, ktr, kbr, kbl) = (tl * KAPPA, tr * KAPPA, br * KAPPA, bl * KAPPA);
    let at = |x: f32, y: f32| Vec2::new(x + offset.x, y + offset.y);
    vec![
        PathCommand::MoveTo(at(tl, 0.0)),
        PathCommand::LineTo(at(width - tr, 0.0)),
        PathCommand::CubicTo {
            control1: at(width - tr + ktr, 0.0),
            control2: at(width, -(tr - ktr)),
            to: at(width, -tr),
        },
        PathCommand::LineTo(at(width, -(height - br))),
        PathCommand::CubicTo {
            control1: at(width, -(height - br + kbr)),
            control2: at(width - br + kbr, -height),
            to: at(width - br, -height),
        },
        PathCommand::LineTo(at(bl, -height)),
        PathCommand::CubicTo {
            control1: at(bl - kbl, -height),
            control2: at(0.0, -(height - bl + kbl)),
            to: at(0.0, -(height - bl)),
        },
        PathCommand::LineTo(at(0.0, -tl)),
        PathCommand::CubicTo {
            control1: at(0.0, -(tl - ktl)),
            control2: at(tl - ktl, 0.0),
            to: at(tl, 0.0),
        },
        PathCommand::Close,
    ]
}

#[cfg(feature = "slug")]
fn rounded_rect_path(width: f32, height: f32, radii: CornerRadii) -> VectorPath {
    VectorPath::new(
        rounded_rect_commands(width, height, radii, Vec2::ZERO),
        FillRule::NonZero,
        Bounds::new(Vec2::new(0.0, -height), Vec2::new(width, 0.0)),
    )
}

/// Reverses a single closed contour's winding direction — the exact
/// `MoveTo`, then a run of `LineTo`/`CubicTo` segments, then `Close`
/// shape every contour [`rounded_rect_commands`] builds. Walks the
/// contour's own vertices (`MoveTo`'s point, then every segment's own
/// endpoint) in reverse order, re-emitting each segment with its
/// direction flipped — a straight `LineTo` reverses trivially, and a
/// `CubicTo`'s own two control points swap places (reversing a Bézier's
/// parameterization swaps which control point is "first").
///
/// [`ring_rect_path`] needs this (#481 round 7, PR #490 review): the
/// renderer's antialiased coverage accumulates each contour's own
/// *signed* winding contribution, so two same-winding contours whose
/// edges land within a pixel of each other (a thin ring, near
/// `blur_radius: 0.0`) *sum* their partial coverage toward full instead
/// of *canceling* it toward the hole a thin ring's edges should produce.
/// Reversing the hole contour relative to its outer one fixes this the
/// same way a TrueType glyph's own counter contour is conventionally
/// wound opposite its outline — [`FillRule::EvenOdd`] only changes how a
/// *binary*, non-antialiased crossing count's parity is read; it says
/// nothing about which way adjacent antialiased edges should combine,
/// and #304's own same-winding convention (`crates/vector2d/src/path.rs`'s
/// own doc, `encode.rs`'s module doc) is correct for contours far enough
/// apart that no single pixel's coverage kernel ever straddles both —
/// this function exists for the caller whose contours can get closer
/// than that.
#[cfg(feature = "slug")]
fn reverse_contour(commands: &[PathCommand]) -> Vec<PathCommand> {
    enum Seg {
        Line,
        Cubic(Vec2, Vec2),
    }
    let PathCommand::MoveTo(start) = commands[0] else {
        panic!("reverse_contour's first command must be MoveTo");
    };
    let mut vertices = vec![start];
    let mut segs = Vec::new();
    for cmd in &commands[1..] {
        match cmd {
            PathCommand::LineTo(to) => {
                segs.push(Seg::Line);
                vertices.push(*to);
            }
            PathCommand::CubicTo {
                control1,
                control2,
                to,
            } => {
                segs.push(Seg::Cubic(*control1, *control2));
                vertices.push(*to);
            }
            PathCommand::Close => {}
            other => panic!("reverse_contour can't reverse {other:?}"),
        }
    }
    let n = segs.len();
    let mut out = vec![PathCommand::MoveTo(vertices[n])];
    for i in (0..n).rev() {
        let to = vertices[i];
        out.push(match segs[i] {
            Seg::Line => PathCommand::LineTo(to),
            Seg::Cubic(c1, c2) => PathCommand::CubicTo {
                control1: c2,
                control2: c1,
                to,
            },
        });
    }
    out.push(PathCommand::Close);
    out
}

/// A rounded-rect *ring*: `outer_radii`'s own contour (local origin `(0,
/// 0)`, same convention as [`rounded_rect_path`]) with a second,
/// *oppositely*-wound `inner_radii` contour (see [`reverse_contour`])
/// punched out as a hole via `FillRule::EvenOdd` (#304's own
/// nested-contour hole-punching mechanism) — a point inside both
/// contours is enclosed by an even number of them and left unfilled;
/// inside only the outer one, an odd number, and filled. `inset` places
/// the inner contour's own local origin at `(inset, -inset)` in the
/// outer contour's local space (this path space's `y` runs negative
/// downward, so a positive world-space inset becomes `+inset` on `x` but
/// `-inset` on `y`) — the caller's own job to compute correctly from
/// both rects sharing [`Shadow::rect`]'s center (see
/// [`push_shadow_ring_layer`]'s own derivation).
#[cfg(feature = "slug")]
fn ring_rect_path(
    outer_w: f32,
    outer_h: f32,
    outer_radii: CornerRadii,
    inset: f32,
    inner_w: f32,
    inner_h: f32,
    inner_radii: CornerRadii,
) -> VectorPath {
    let mut commands = rounded_rect_commands(outer_w, outer_h, outer_radii, Vec2::ZERO);
    let inner = rounded_rect_commands(inner_w, inner_h, inner_radii, Vec2::new(inset, -inset));
    commands.extend(reverse_contour(&inner));
    VectorPath::new(
        commands,
        FillRule::EvenOdd,
        Bounds::new(Vec2::new(0.0, -outer_h), Vec2::new(outer_w, 0.0)),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    // `Color`/`CornerRadii` are only in scope unconditionally here (not via
    // `super::*`, which only imports them under `slug`) because the
    // off-`slug` test below needs both to build a `Shadow` literal too.
    use crate::types::{Color, CornerRadii, Point, Primitive, Rect, Size};

    fn scene() -> Scene {
        Scene::new(Size::new(400.0, 400.0))
    }

    #[cfg(not(feature = "slug"))]
    #[test]
    fn off_slug_emits_the_unchanged_shadow_primitive() {
        let shadow = Shadow {
            rect: Rect::new(Point::new(10.0, 10.0), Size::new(60.0, 40.0)),
            blur_radius: 6.0,
            spread: 2.0,
            color: Color::rgba(0.0, 0.0, 0.0, 0.3),
            corner_radii: CornerRadii::all(8.0),
        };
        let mut s = scene();
        emit_shadow(&mut s, shadow);
        assert_eq!(s.primitives, vec![Primitive::Shadow(shadow)]);
    }

    #[cfg(feature = "slug")]
    fn shadow_color() -> Color {
        Color::rgba(0.0, 0.0, 0.0, 0.3)
    }

    /// A pure `spread` (`blur_radius: 0.0`) has no blur to fall off across —
    /// CSS draws that distinction at `blur_radius`, not at `spread` — so
    /// this is still the pre-#481 single fill-only path, unchanged.
    #[cfg(feature = "slug")]
    #[test]
    fn on_slug_with_zero_blur_radius_emits_exactly_one_fill_only_vector_path() {
        let shadow = Shadow {
            rect: Rect::new(Point::new(10.0, 10.0), Size::new(60.0, 40.0)),
            blur_radius: 0.0,
            spread: 2.0,
            color: shadow_color(),
            corner_radii: CornerRadii::all(8.0),
        };
        let mut s = scene();
        emit_shadow(&mut s, shadow);
        assert_eq!(s.primitives.len(), 1);
        let placed = match &s.primitives[0] {
            Primitive::VectorPath(v) => v,
            other => panic!("expected a VectorPath primitive, got {other:?}"),
        };
        assert!(placed.stroke.is_none(), "a shadow has no stroke");
        assert_eq!(
            placed.fill_color,
            Some(shadow.color.multiply_alpha(0.6)),
            "the vector lane must match tessellate_shadow's own alpha approximation"
        );
        assert!(
            !s.primitives
                .iter()
                .any(|p| matches!(p, Primitive::Shadow(_))),
            "slug-on must not also emit the triangulated Shadow primitive"
        );
    }

    /// #481: once `blur_radius` is positive, a single flat rect no longer
    /// approximates the blur — a single-core-layer-plus-`BLUR_LAYERS`-rings
    /// stack must emit instead (#481 round 4 restructured the gradient
    /// from solid disks to rings around a dedicated core — see
    /// [`push_shadow_ring_layer`]'s own doc), each one reachable only
    /// through `src-over` compositing with its neighbors (this test can't
    /// observe that compositing directly — `card_shadow_vector_gpu.rs`'s
    /// GPU pixel tests do — but it does pin the per-layer alpha
    /// `layer_alpha` must produce, and that every layer is still a bare
    /// fill-only path).
    #[cfg(feature = "slug")]
    #[test]
    fn on_slug_with_blur_emits_concentric_layers_approximating_a_soft_falloff() {
        let shadow = Shadow {
            rect: Rect::new(Point::new(10.0, 10.0), Size::new(60.0, 40.0)),
            blur_radius: 6.0,
            spread: 2.0,
            color: shadow_color(),
            corner_radii: CornerRadii::all(8.0),
        };
        let mut s = scene();
        emit_shadow(&mut s, shadow);

        assert_eq!(
            s.primitives.len(),
            BLUR_LAYERS as usize + 1,
            "a soft halo needs one core layer plus BLUR_LAYERS falloff \
             rings, not the single flat rect the pre-#481 shape painted"
        );
        assert!(
            !s.primitives
                .iter()
                .any(|p| matches!(p, Primitive::Shadow(_))),
            "slug-on must not also emit the triangulated Shadow primitive"
        );

        let effective_alpha = shadow.color.a * 0.6;
        let expected_ring_alpha = layer_alpha(effective_alpha, BLUR_LAYERS);
        for (index, primitive) in s.primitives.iter().enumerate() {
            let placed = match primitive {
                Primitive::VectorPath(v) => v,
                other => panic!("expected a VectorPath primitive, got {other:?}"),
            };
            assert!(placed.stroke.is_none(), "a shadow layer has no stroke");
            let alpha = placed
                .fill_color
                .expect("a shadow layer is always fill-only")
                .a;
            if index == 0 {
                // The core: one single, un-split layer at the full
                // `effective_alpha` — not one of the gradient's own
                // per-ring alphas.
                assert!(
                    (alpha - effective_alpha).abs() < 1e-5,
                    "the core layer must carry the full, un-split \
                     effective_alpha — got {alpha}, expected {effective_alpha}"
                );
            } else {
                assert!(
                    (alpha - expected_ring_alpha).abs() < 1e-5,
                    "every ring shares the same per-ring alpha so stacking \
                     (not summing) reconstructs the original effective alpha \
                     where every ring overlaps — got {alpha}, expected \
                     {expected_ring_alpha}"
                );
            }
        }
    }

    /// All the endpoints (on-curve `to`s *and* off-curve controls) a
    /// [`PathCommand`] carries — used below to recover a contour's actual
    /// bounding box from its real emitted commands, not from re-deriving
    /// what it *should* be from the same formula the code under test uses.
    #[cfg(feature = "slug")]
    fn command_points(cmd: &PathCommand) -> Vec<Vec2> {
        match cmd {
            PathCommand::MoveTo(p) | PathCommand::LineTo(p) => vec![*p],
            PathCommand::QuadTo { control, to } => vec![*control, *to],
            PathCommand::CubicTo {
                control1,
                control2,
                to,
            } => vec![*control1, *control2, *to],
            PathCommand::Close => vec![],
            // `#[non_exhaustive]`: this module never emits any other
            // variant (only `MoveTo`/`LineTo`/`CubicTo`/`Close`, per
            // `rounded_rect_commands`), so there's nothing real to handle.
            _ => vec![],
        }
    }

    /// The shoelace-formula signed area of `commands`' own anchor points
    /// (`MoveTo`/`LineTo`/`CubicTo`'s endpoint, not its control points) —
    /// positive for one winding direction, negative for the other,
    /// regardless of the contour's absolute size or position. Exact
    /// polygon winding, not the true curved contour's, but every corner's
    /// kappa-circle cubic stays on the same side of its own chord as the
    /// straight edges around it, so it never flips the overall sign.
    #[cfg(feature = "slug")]
    fn signed_area(commands: &[PathCommand]) -> f32 {
        let mut points = Vec::new();
        for cmd in commands {
            match cmd {
                PathCommand::MoveTo(p) | PathCommand::LineTo(p) => points.push(*p),
                PathCommand::QuadTo { to, .. } | PathCommand::CubicTo { to, .. } => {
                    points.push(*to)
                }
                PathCommand::Close => {}
                _ => {}
            }
        }
        let mut area = 0.0;
        for i in 0..points.len() {
            let a = points[i];
            let b = points[(i + 1) % points.len()];
            area += a.x * b.y - b.x * a.y;
        }
        area * 0.5
    }

    /// The axis-aligned bounding box of every point `commands` carries —
    /// exact for this module's kappa-circle rounded-rect contours, since
    /// every control point stays within the final shape's own box (the
    /// whole purpose of the kappa constant).
    #[cfg(feature = "slug")]
    fn bounding_box(commands: &[PathCommand]) -> (f32, f32, f32, f32) {
        let mut min_x = f32::INFINITY;
        let mut max_x = f32::NEG_INFINITY;
        let mut min_y = f32::INFINITY;
        let mut max_y = f32::NEG_INFINITY;
        for cmd in commands {
            for p in command_points(cmd) {
                min_x = min_x.min(p.x);
                max_x = max_x.max(p.x);
                min_y = min_y.min(p.y);
                max_y = max_y.max(p.y);
            }
        }
        (min_x, max_x, min_y, max_y)
    }

    /// #481 round 4 (PR #490 review): pins the actual *geometry* a ring
    /// layer emits, not just its primitive count/alpha (the tests above
    /// already cover those) — a ring whose inner hole lands in the wrong
    /// place (e.g. the sign of the `y` inset flipped) would still pass
    /// every other test here, since none of them inspect a path's
    /// commands or fill rule directly, and `card_shadow_vector_gpu.rs`'s
    /// GPU probes all happen to sit inside the un-expanded rect — i.e.
    /// inside *any* correctly- or incorrectly-placed hole either way.
    #[cfg(feature = "slug")]
    #[test]
    fn ring_layers_punch_their_hole_at_exactly_hard_amount_not_the_core() {
        let rect = Rect::new(Point::new(10.0, 10.0), Size::new(60.0, 40.0));
        let hard_amount = 2.0_f32;
        let blur_radius = 6.0_f32;
        let shadow = Shadow {
            rect,
            blur_radius,
            spread: hard_amount,
            color: shadow_color(),
            corner_radii: CornerRadii::all(8.0),
        };
        let mut s = scene();
        emit_shadow(&mut s, shadow);

        let core = match &s.primitives[0] {
            Primitive::VectorPath(v) => v,
            other => panic!("expected a VectorPath primitive, got {other:?}"),
        };
        assert_eq!(
            core.path.fill,
            FillRule::NonZero,
            "the core is a solid disk, not a ring — it must stay NonZero"
        );
        let core_move_tos = core
            .path
            .commands
            .iter()
            .filter(|c| matches!(c, PathCommand::MoveTo(_)))
            .count();
        assert_eq!(core_move_tos, 1, "the core has exactly one contour");

        let outer_amount = hard_amount + blur_radius * 0.35; // step 0, the widest ring
        let inset = outer_amount - hard_amount;
        let outer_w = rect.size.width + 2.0 * outer_amount;
        let outer_h = rect.size.height + 2.0 * outer_amount;

        let ring = match &s.primitives[1] {
            Primitive::VectorPath(v) => v,
            other => panic!("expected a VectorPath primitive, got {other:?}"),
        };
        assert_eq!(
            ring.path.fill,
            FillRule::EvenOdd,
            "a ring punches a hole, so it must be EvenOdd"
        );
        let move_tos: Vec<usize> = ring
            .path
            .commands
            .iter()
            .enumerate()
            .filter(|(_, c)| matches!(c, PathCommand::MoveTo(_)))
            .map(|(i, _)| i)
            .collect();
        assert_eq!(
            move_tos.len(),
            2,
            "a ring has exactly two contours (outer + hole)"
        );
        let (outer_commands, inner_commands) = ring.path.commands.split_at(move_tos[1]);

        let eps = 1e-3;
        let (ox_min, ox_max, oy_min, oy_max) = bounding_box(outer_commands);
        assert!(
            (ox_min - 0.0).abs() < eps
                && (ox_max - outer_w).abs() < eps
                && (oy_min - (-outer_h)).abs() < eps
                && (oy_max - 0.0).abs() < eps,
            "the ring's outer contour must span the full expanded rect — \
             got x:[{ox_min},{ox_max}] y:[{oy_min},{oy_max}], expected \
             x:[0,{outer_w}] y:[{},0]",
            -outer_h
        );

        // The hole's own bounding box, inset by `inset` from the outer
        // one on every side — `y` runs negative downward in this path
        // space, so the hole's *bottom* (its less-negative `y` edge) sits
        // `inset` above the outer contour's own bottom (`0.0`), and its
        // top sits `inset` below the outer contour's own top (`-outer_h`).
        let (ix_min, ix_max, iy_min, iy_max) = bounding_box(inner_commands);
        assert!(
            (ix_min - inset).abs() < eps
                && (ix_max - (outer_w - inset)).abs() < eps
                && (iy_min - (-(outer_h - inset))).abs() < eps
                && (iy_max - (-inset)).abs() < eps,
            "the ring's hole must sit exactly `hard_amount` from the \
             shadow's own rect (inset {inset} from the outer contour on \
             every side) — got x:[{ix_min},{ix_max}] y:[{iy_min},{iy_max}], \
             expected x:[{inset},{}] y:[{},{}]",
            outer_w - inset,
            -(outer_h - inset),
            -inset
        );

        // #481 round 7 (PR #490 review): the hole must wind *opposite*
        // its outer contour, not merely sit in the right place. This
        // renderer's antialiased coverage accumulates each contour's own
        // *signed* winding contribution (`slug.wgsl`'s `fill_rule_fold`);
        // two same-winding contours whose edges land within a pixel of
        // each other (a thin ring, near `blur_radius: 0.0`) then *sum*
        // their partial coverage toward full instead of *canceling* it
        // toward zero, producing a visible dark seam the instant
        // `blur_radius` leaves `0.0` — invisible to every bounding-box
        // check above, which only sees where each contour's edges *are*,
        // not which way the fill rasterizer reads them.
        let outer_sign = signed_area(outer_commands).signum();
        let inner_sign = signed_area(inner_commands).signum();
        assert_ne!(
            outer_sign,
            inner_sign,
            "the ring's hole contour must wind opposite its outer contour \
             (signed areas {} and {}) so antialiased coverage cancels \
             between nearly-coincident edges instead of summing",
            signed_area(outer_commands),
            signed_area(inner_commands)
        );
    }

    /// #481 round 7 (PR #490 review): [`reverse_contour`] must actually
    /// flip a contour's winding (its own purpose), and reversing twice
    /// must return to the original — both the point sequence (walked in
    /// the opposite order) and each cubic's own two control points
    /// (swapped back).
    #[cfg(feature = "slug")]
    #[test]
    fn reverse_contour_flips_winding_and_is_its_own_inverse() {
        let original =
            rounded_rect_commands(60.0, 40.0, CornerRadii::all(8.0), Vec2::new(3.0, -5.0));
        let reversed = reverse_contour(&original);
        let twice = reverse_contour(&reversed);

        let original_sign = signed_area(&original).signum();
        let reversed_sign = signed_area(&reversed).signum();
        assert_ne!(
            original_sign,
            reversed_sign,
            "reversing a contour must flip its winding sign — original \
             area {}, reversed area {}",
            signed_area(&original),
            signed_area(&reversed)
        );

        let eps = 1e-4;
        assert_eq!(
            twice.len(),
            original.len(),
            "reversing twice must produce the same number of commands"
        );
        for (a, b) in twice.iter().zip(original.iter()) {
            match (a, b) {
                (PathCommand::MoveTo(pa), PathCommand::MoveTo(pb))
                | (PathCommand::LineTo(pa), PathCommand::LineTo(pb)) => {
                    assert!(
                        (pa.x - pb.x).abs() < eps && (pa.y - pb.y).abs() < eps,
                        "reversing twice must return to the original point — \
                         got {pa:?}, expected {pb:?}"
                    );
                }
                (
                    PathCommand::CubicTo {
                        control1: c1a,
                        control2: c2a,
                        to: ta,
                    },
                    PathCommand::CubicTo {
                        control1: c1b,
                        control2: c2b,
                        to: tb,
                    },
                ) => {
                    assert!(
                        (c1a.x - c1b.x).abs() < eps
                            && (c1a.y - c1b.y).abs() < eps
                            && (c2a.x - c2b.x).abs() < eps
                            && (c2a.y - c2b.y).abs() < eps
                            && (ta.x - tb.x).abs() < eps
                            && (ta.y - tb.y).abs() < eps,
                        "reversing twice must return to the original cubic — \
                         got {a:?}, expected {b:?}"
                    );
                }
                (PathCommand::Close, PathCommand::Close) => {}
                _ => panic!("reversing twice changed a command's own kind: {a:?} vs {b:?}"),
            }
        }
    }

    /// #481 round 3 (PR #490 review): `safe_layer_count` must fall back
    /// toward fewer layers once `effective_alpha` is faint enough that
    /// `BLUR_LAYERS` equal layers would each round away to nothing on an
    /// 8-bit target (see [`MIN_LAYER_ALPHA`]'s own doc for the exact
    /// quantization math), while a comfortably loud shadow still gets the
    /// full gradient.
    #[cfg(feature = "slug")]
    #[test]
    fn safe_layer_count_falls_back_for_a_faint_shadow_but_not_a_loud_one() {
        // `color.a: 0.02` is the review's own reproduction case —
        // `effective_alpha ≈ 0.012`. Splitting that across all 8
        // `BLUR_LAYERS` would give each layer `1 - 0.988^(1/8) ≈ 0.0015`,
        // under half of `MIN_LAYER_ALPHA` (`1/255 ≈ 0.00392`) — too faint
        // to register. `safe_layer_count` instead picks the largest count
        // that still clears the floor: 3 equal layers at `1 - 0.988^(1/3)
        // ≈ 0.00402`, just over `MIN_LAYER_ALPHA`, not the single-layer
        // floor (reserved for an `effective_alpha` fainter than even *two*
        // layers could safely split).
        let faint = safe_layer_count(0.02 * 0.6, BLUR_LAYERS);
        assert_eq!(
            faint, 3,
            "a shadow this faint must fall back to fewer layers (not \
             BLUR_LAYERS), each individually loud enough for an 8-bit \
             target to register"
        );

        // `card_shadow`'s own real, long-calibrated light-theme token
        // (`color.a: 0.35`, `effective_alpha: 0.21`) is loud enough that
        // even `BLUR_LAYERS` equal layers each clear `MIN_LAYER_ALPHA` —
        // must still get the full gradient, unaffected by this fallback.
        let loud = safe_layer_count(0.35 * 0.6, BLUR_LAYERS);
        assert_eq!(
            loud, BLUR_LAYERS,
            "a shadow this loud must still get the full BLUR_LAYERS gradient"
        );

        // Every layer `safe_layer_count` actually picks must clear
        // `MIN_LAYER_ALPHA` itself — the property the whole function
        // exists to guarantee, checked directly rather than only via the
        // two example alphas above. Only `effective_alpha` values that
        // themselves already clear `MIN_LAYER_ALPHA` are included: an
        // `effective_alpha` fainter than that has no layer count (not even
        // the guaranteed-safe `1`) that can satisfy the floor — a single
        // layer's own alpha *is* `effective_alpha`, so it's bounded by how
        // faint the token itself is, the same 8-bit-precision wall #464
        // tracks separately, not something `safe_layer_count` can fix.
        for effective_alpha in [0.005, 0.012, 0.05, 0.1, 0.21, 0.35, 0.5] {
            let layers = safe_layer_count(effective_alpha, BLUR_LAYERS);
            let alpha = layer_alpha(effective_alpha, layers);
            assert!(
                alpha >= MIN_LAYER_ALPHA - 1e-6,
                "safe_layer_count({effective_alpha}, {BLUR_LAYERS}) picked \
                 {layers} layers, whose own per-layer alpha {alpha} is \
                 below MIN_LAYER_ALPHA ({MIN_LAYER_ALPHA})"
            );
        }
    }

    /// Reconstructs the composited `src-over` alpha at `distance` pixels
    /// outside `emit_shadow`'s own (unexpanded) rect, from the real emitted
    /// layer geometry/alpha — not a hand-rolled duplicate of `emit_shadow`'s
    /// own math, so a test using this can't pass by sharing a bug with the
    /// function under test. Only the x-axis offset is used to recover each
    /// layer's own outer `amount` (`Rect::expand`'s origin shift is
    /// identical on both axes), which is exact for every `Shadow` this
    /// module's tests build.
    ///
    /// `hard_amount` distinguishes the core from a ring (#481 round 4):
    /// the core's own outer `amount` is always exactly `hard_amount`
    /// (within float slack), and it covers `distance` whenever `distance
    /// <= amount`; any other primitive is a ring whose hole stops at
    /// `hard_amount`, so it only covers `distance` when `hard_amount <
    /// distance <= amount`. A `distance` at or inside `hard_amount` is
    /// therefore only ever covered by the core, matching
    /// [`push_shadow_ring_layer`]'s own contract.
    #[cfg(feature = "slug")]
    fn composite_alpha_at(
        primitives: &[Primitive],
        rect_origin_x: f32,
        hard_amount: f32,
        distance: f32,
    ) -> f32 {
        let mut uncovered = 1.0_f32;
        for primitive in primitives {
            let Primitive::VectorPath(placed) = primitive else {
                continue;
            };
            let amount = rect_origin_x - placed.origin_px[0];
            // A little slack for float error — `distance`/`hard_amount`
            // are chosen comfortably inside or outside each layer's own
            // `amount` in every test using this, never right on a
            // boundary.
            let is_core = (amount - hard_amount).abs() < 1e-4;
            let covers = if is_core {
                distance <= amount + 1e-4
            } else {
                distance > hard_amount + 1e-4 && distance <= amount + 1e-4
            };
            if covers {
                let alpha = placed.fill_color.map(|c| c.a).unwrap_or(0.0);
                uncovered *= 1.0 - alpha;
            }
        }
        1.0 - uncovered
    }

    /// #481 round 2 (PR #490 review): an earlier cut of this fix spread
    /// *every* layer across the full combined `spread + blur_radius * 0.35`
    /// amount, which incorrectly turned `spread` itself into part of the
    /// gradient — a point deep inside the solid `spread` core read a
    /// *different* composite alpha depending on whether `blur_radius` was
    /// exactly `0.0` or merely small, even though CSS spread has nothing to
    /// do with blur (concretely: `spread: 20.0`'s own `effective_alpha` at
    /// 12px in dropped from `0.21` to `0.111` the moment `blur_radius` went
    /// from `0.0` to `0.01`). This pins the fix: composite alpha at a point
    /// well inside `spread`'s own radius must read the same
    /// `effective_alpha` whether `blur_radius` is `0.0` or a small positive
    /// value.
    #[cfg(feature = "slug")]
    #[test]
    fn composite_alpha_inside_the_spread_core_is_unaffected_by_a_small_blur_radius() {
        let rect = Rect::new(Point::new(0.0, 0.0), Size::new(200.0, 200.0));
        let spread = 20.0;
        // Comfortably inside `spread` (20px) on both sides of this
        // comparison — this is the solid core CSS says blur has no business
        // touching.
        let probe_distance = 12.0;

        // Two `color.a` values: `0.35` takes the full-`BLUR_LAYERS` path
        // (`safe_layer_count` picks 8), `0.02` takes the stepped-down path
        // (#481 round 3 — `safe_layer_count` picks 3) — proving round 1's
        // "spread shouldn't taper with blur" fix holds on *both* sides of
        // round 3's fallback, not just the loud case that happens not to
        // exercise it.
        for color_alpha in [0.35_f32, 0.02] {
            let color = Color::rgba(0.0, 0.0, 0.0, color_alpha);
            let effective_alpha = color.a * 0.6;

            let zero_blur = Shadow {
                rect,
                blur_radius: 0.0,
                spread,
                color,
                corner_radii: CornerRadii::all(0.0),
            };
            let mut s_zero = scene();
            emit_shadow(&mut s_zero, zero_blur);
            let alpha_zero_blur =
                composite_alpha_at(&s_zero.primitives, rect.origin.x, spread, probe_distance);

            let tiny_blur = Shadow {
                blur_radius: 0.01,
                ..zero_blur
            };
            let mut s_tiny = scene();
            emit_shadow(&mut s_tiny, tiny_blur);
            let alpha_tiny_blur =
                composite_alpha_at(&s_tiny.primitives, rect.origin.x, spread, probe_distance);

            let eps = 1e-3;
            assert!(
                (alpha_zero_blur - effective_alpha).abs() < eps,
                "blur_radius: 0.0 must read the full effective_alpha this deep \
                 inside spread, got {alpha_zero_blur}, expected \
                 ~{effective_alpha} (color.a: {color_alpha})"
            );
            assert!(
                (alpha_tiny_blur - effective_alpha).abs() < eps,
                "a tiny positive blur_radius must not change the composite alpha \
                 this deep inside spread's own hard-edged core — got \
                 {alpha_tiny_blur}, expected ~{effective_alpha} (same as \
                 blur_radius: 0.0, color.a: {color_alpha})"
            );
        }
    }

    /// The acceptance criterion at the structural level: a `Shadow`'s vector
    /// corner arc must share its paired `Quad`'s own arc *center*, with a
    /// radius larger by exactly each layer's own expansion — proven here by
    /// reconstructing both lanes' expected geometry independently (not by
    /// calling `emit_shadow` for one side and `tessellation`'s helpers for
    /// the other, so the test can't pass by the two sides sharing a bug).
    ///
    /// #481 turned the single layer this test originally checked into a
    /// core layer plus `BLUR_LAYERS` falloff rings (#481 round 4) — checked
    /// here for *every* layer, not just the outermost: the arc-center
    /// invariant [`push_shadow_layer`]'s own doc proves is independent of
    /// `amount`, so it must hold regardless of which outer `amount` a
    /// given layer (core or ring) uses — a ring's own *outer* contour
    /// follows the identical arc-center math as a solid layer's; its inner
    /// hole doesn't change where its outer arc's center sits.
    #[cfg(feature = "slug")]
    #[test]
    fn vector_corner_arc_shares_the_paired_quads_arc_center() {
        let rect = Rect::new(Point::new(20.0, 30.0), Size::new(100.0, 60.0));
        let quad_radii = CornerRadii {
            top_left: 4.0,
            top_right: 12.0,
            bottom_right: 6.0,
            bottom_left: 18.0,
        };
        let blur_radius = 10.0;
        let spread = 3.0;
        let hard_amount = spread;
        let blur_extent = blur_radius * 0.35;

        let shadow = Shadow {
            rect,
            blur_radius,
            spread,
            color: shadow_color(),
            corner_radii: quad_radii,
        };
        let mut s = scene();
        emit_shadow(&mut s, shadow);
        assert_eq!(s.primitives.len(), BLUR_LAYERS as usize + 1);

        // The Quad's own top-left arc center (tessellation.rs convention):
        // `rect.origin + (radius, radius)`.
        let quad_center_x = rect.origin.x + quad_radii.top_left;
        let quad_center_y = rect.origin.y + quad_radii.top_left;
        let eps = 1e-4;

        for (index, primitive) in s.primitives.iter().enumerate() {
            let placed = match primitive {
                Primitive::VectorPath(v) => v,
                other => panic!("expected a VectorPath primitive, got {other:?}"),
            };
            // Index `0` is the core, at exactly `hard_amount`; every
            // index after it is a ring, step `index - 1` of `BLUR_LAYERS`,
            // same outer-radius formula `emit_shadow` itself steps through.
            let amount = if index == 0 {
                hard_amount
            } else {
                let step = (index - 1) as u32;
                hard_amount + blur_extent * (BLUR_LAYERS - step) as f32 / BLUR_LAYERS as f32
            };

            // The vector shadow's placed top-left arc center, in screen
            // space: local (0, 0) is screen top-left (`origin_px`), so the
            // arc center sits `grown_radius` away from `origin_px` on each
            // axis — `origin_px` is itself this layer's *expanded* rect
            // origin (`rect.origin - amount`), and `grown_radius` is
            // `quad_radii.top_left + amount`, so the two offsetting
            // `amount` terms cancel: the center must land exactly on the
            // Quad's own arc center, not `amount` away from it, for every
            // layer regardless of its own `amount`.
            let [ox, oy] = placed.origin_px;
            let grown_tl = quad_radii.top_left + amount;
            let shadow_center_x = ox + grown_tl;
            let shadow_center_y = oy + grown_tl;

            assert!(
                (shadow_center_x - quad_center_x).abs() < eps
                    && (shadow_center_y - quad_center_y).abs() < eps,
                "layer {index}'s shadow arc center must exactly match the quad's own arc center: \
                 shadow ({shadow_center_x}, {shadow_center_y}), quad ({quad_center_x}, {quad_center_y})"
            );
        }
    }

    #[cfg(feature = "slug")]
    #[test]
    fn zero_radius_grows_to_the_expansion_amount_per_css_spread_semantics() {
        // CSS box-shadow spec: a positive spread grows border-radius too,
        // even from zero — a square box's shadow still gains rounded
        // corners once spread is positive. `blur_radius` is this codebase's
        // own spread-equivalent fudge factor (`* 0.35`), so it must behave
        // the same way.
        let shadow = Shadow {
            rect: Rect::new(Point::new(0.0, 0.0), Size::new(40.0, 40.0)),
            blur_radius: 0.0,
            spread: 5.0,
            color: shadow_color(),
            corner_radii: CornerRadii::all(0.0),
        };
        let mut s = scene();
        emit_shadow(&mut s, shadow);
        let placed = match &s.primitives[0] {
            Primitive::VectorPath(v) => v,
            other => panic!("expected a VectorPath primitive, got {other:?}"),
        };
        // A corner radius of exactly `spread` manifests as a `CubicTo`
        // whose `to` point is `spread` away from the local corner — proven
        // indirectly by bounds: the path's local bounds are still the full
        // expanded rect regardless of radius, so check the first command
        // directly.
        match placed.path.commands.first() {
            Some(PathCommand::MoveTo(p)) => assert!(
                (p.x - 5.0).abs() < 1e-4,
                "zero-radius corner must still grow to the spread amount, got {p:?}"
            ),
            other => panic!("expected MoveTo as the first command, got {other:?}"),
        }
    }

    #[cfg(feature = "slug")]
    #[test]
    fn asymmetric_radii_round_trip_through_the_contour() {
        let radii = CornerRadii {
            top_left: 2.0,
            top_right: 4.0,
            bottom_right: 6.0,
            bottom_left: 8.0,
        };
        let path = rounded_rect_path(50.0, 30.0, radii);
        assert!(matches!(
            path.commands.first(),
            Some(PathCommand::MoveTo(_))
        ));
        assert!(matches!(path.commands.last(), Some(PathCommand::Close)));
        assert_eq!(
            path.commands
                .iter()
                .filter(|c| matches!(c, PathCommand::CubicTo { .. }))
                .count(),
            4,
            "one cubic arc per corner"
        );
        match path.commands.first() {
            Some(PathCommand::MoveTo(p)) => assert_eq!(p.x, radii.top_left),
            other => panic!("expected MoveTo as the first command, got {other:?}"),
        }
    }
}
