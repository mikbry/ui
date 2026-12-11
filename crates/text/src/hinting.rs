//! From-scratch y-axis grid-fitting for resolved glyph outlines (#261).
//!
//! Real font hinting ("grid-fitting") snaps outline-defining points onto
//! pixel boundaries at a target size, so a stem or crossbar that would
//! otherwise straddle two pixel rows lands cleanly on one — the structural
//! reason hinted text looks crisper than an unhinted outline at the same
//! pixel density, independent of anti-aliasing quality.
//!
//! This module implements a simplified variant of TrueType's classic
//! two-pass algorithm, y-axis only for [`HintingMode::Light`]/`Normal`/
//! `Autohint`: touch every **on-curve** point that is a local y extremum
//! relative to its nearest on-curve neighbours (off-curve
//! [`OutlineCommand::QuadTo`] control points are never touch candidates —
//! they aren't rasterized points themselves, only the curve they help
//! define is, and touching one directly can warp a small round feature
//! like a dotted 'i'’s dot into a visibly broken shape), snap those
//! touched heights to the pixel grid **glyph-wide** (see `snap_levels`
//! for why per-contour snapping is wrong), then interpolate every other
//! point's y proportionally between its two nearest touched neighbours —
//! the same "interpolate untouched points" (IUP) rule TrueType bytecode
//! hints apply, without the bytecode VM or any stem/zone metadata a real
//! hinter would also consult. [`HintingMode::Full`] additionally runs the
//! identical pass on x (see `hint_x_axis`); every mode leaves advances,
//! kerning, and layout — a glyph's pen position relative to its
//! neighbours — untouched *within this module*: only the rasterized shape
//! this module returns ever differs under hinting. (`Full` is the one
//! exception one layer up: `mikui-vector2d-wgpu`'s own `pack` additionally
//! snaps a `Full`-hinted glyph's own pen x to the physical pixel grid, so
//! its x-axis grid-fit here actually lands on a device pixel — see
//! [`HintingMode::Full`]'s own doc.)
//!
//! A single glyph outline is frequently built from *several* contours whose
//! features are coupled — an 'e'’s crossbar has its top edge on the inner
//! (eye) contour and its bottom edge on the outer contour; 'o'/'c' split
//! their stroke the same way; an 'i' splits its stem and dot across two
//! disjoint contours entirely. Snapping each contour's touched heights in
//! isolation can't see that coupling, so two edges a fixed, often
//! sub-pixel, distance apart can independently round onto the very same
//! row and erase the whole feature — a regression, not a crisper glyph.
//! `snap_levels` builds one glyph-wide, ascending table of distinct
//! touched heights (gathered from *every* contour before any rounding
//! happens) and enforces a minimum 1-device-pixel gap between any two
//! levels that were genuinely distinct — merging levels close enough in
//! font-space to be the same feature (an overshoot a fraction of a pixel
//! off some other zone) onto one shared row instead, so collapsing an
//! overshoot stays "crisper", and separating a real stroke stays intact.
//!
//! [`HintingMode::Autohint`] goes one step further than `Normal`'s own
//! per-glyph stem pass: it re-anchors a matching edge onto a font-wide
//! alignment zone (see `BlueZones`/`compute_blue_zones`/`apply_blue_zones`)
//! instead of that glyph's own independently-resolved row, so every
//! capital's cap-height and every x-height letter's top land on the exact
//! same row glyph-to-glyph — real cross-glyph consistency, not just a
//! single glyph's own internal consistency.
//!
//! Per the workspace's "own the stack" commitment ([`crate`] module docs),
//! this is written from scratch — no external hinting/shaping crate.

use crate::outline::{GlyphOutline, OutlineCommand};
use crate::sfnt::bounds_of;
use crate::system::HintingMode;

/// Grid-fit `outline`'s y-coordinates for rendering at `scale_px_per_unit`
/// (device pixels per font design unit — e.g. `font_size_px / units_per_em`)
/// under `mode`. Equivalent to [`hint_outline_with_zones`] with `zones:
/// None` — every mode but `Autohint` ignores zones entirely, so this is the
/// right entry point for every caller except `mikui-vector2d`'s own
/// `sfnt_bridge::extract_slug_glyph` (one crate up — see this crate's own
/// "own the stack"/layering docs), which has a real [`BlueZones`] on hand
/// for `Autohint` and calls [`hint_outline_with_zones`] directly instead.
pub fn hint_outline(
    outline: &GlyphOutline,
    scale_px_per_unit: f32,
    mode: HintingMode,
) -> GlyphOutline {
    hint_outline_with_zones(outline, scale_px_per_unit, mode, None)
}

/// [`hint_outline`]'s full implementation, with an optional font-wide
/// [`BlueZones`] for [`HintingMode::Autohint`] to re-anchor matching edges
/// onto (see `apply_blue_zones`) — every other mode ignores `zones`
/// entirely, even when `Some`.
///
/// [`HintingMode::None`] is a true pass-through: an identical clone of
/// `outline`, no grid-fitting applied. [`HintingMode::Light`] snaps every
/// touched point independently; `Normal`/`Full`/`Autohint` additionally pair
/// touched edges into stems and snap each pair's width as a unit (see
/// `snap_stems_and_edges`) — see [`HintingMode`]'s own doc comment for
/// exactly what each of those three modes adds on top of that shared stem
/// pass. A non-positive `scale_px_per_unit` (never produced by a real
/// layout, but not a type error either) also passes the outline through
/// unchanged rather than dividing by zero.
pub fn hint_outline_with_zones(
    outline: &GlyphOutline,
    scale_px_per_unit: f32,
    mode: HintingMode,
    zones: Option<&BlueZones>,
) -> GlyphOutline {
    // `scale_px_per_unit > 0.0` is false for NaN too, so the `!` below
    // passes a non-finite scale through unhinted rather than dividing by
    // zero or propagating NaN into every coordinate.
    let scale_is_positive = scale_px_per_unit > 0.0;
    if mode == HintingMode::None || !scale_is_positive {
        return outline.clone();
    }

    // `Full` grid-fits x the same way every other non-`Light` mode grid-fits
    // y — see `hint_x_axis` — as a genuinely separate pass on top of this
    // function's own (always-run) y-axis pass below, rather than replacing
    // it.
    if mode == HintingMode::Full {
        let y_hinted =
            hint_outline_with_zones(outline, scale_px_per_unit, HintingMode::Normal, None);
        return hint_x_axis(&y_hinted, scale_px_per_unit);
    }

    let mut commands = outline.commands.clone();

    // Pass 1: split into contours and collect each one's traversal-ordered
    // point sequence (`ys`/`on_curve`) plus which on-curve points are
    // touched — a local y extremum relative to their nearest on-curve
    // neighbours, skipping over any off-curve control points in between
    // (see the module docs for why control points are never themselves
    // touch candidates).
    let mut contours: Vec<Contour> = Vec::new();
    let mut start = 0usize;
    while start < commands.len() {
        let mut end = start + 1;
        while end < commands.len() && !matches!(commands[end], OutlineCommand::MoveTo { .. }) {
            end += 1;
        }
        contours.push(Contour::collect(&commands[start..end], start));
        start = end;
    }

    // Pass 2: one glyph-wide, ascending table of every distinct touched
    // height across *every* contour (see [`snap_levels`]) — built before
    // any rounding happens, so a stroke split across two contours (an
    // 'e'’s crossbar, an 'i'’s stem vs. its dot) still gets the minimum-
    // separation protection a per-contour table can't see.
    //
    // `Light` snaps every touched point independently; every other mode
    // first pairs touched edges into stems (see [`snap_stems_and_edges`])
    // and snaps each pair's width as a unit instead — real stem-width
    // preservation rather than `Light`'s own independent-rounding
    // imprecision (see [`snap_levels`]'s doc comment for the gap this
    // closes). Pairing needs each edge's x-span and ink side, which needs
    // this glyph's own dominant winding sign ([`signed_area`], summed
    // across every contour so a solid outer contour's larger magnitude
    // naturally dominates a hole's).
    let levels = if mode == HintingMode::Light {
        let touched_ys: Vec<f32> = contours
            .iter()
            .flat_map(|c| {
                c.ys.iter()
                    .zip(c.touched.iter())
                    .filter(|&(_, &t)| t)
                    .map(|(&y, _)| y)
            })
            .collect();
        snap_levels(&touched_ys, scale_px_per_unit)
    } else {
        let orientation_sign: f32 = contours.iter().map(|c| signed_area(&c.xs, &c.ys)).sum();
        let mut edges: Vec<GlyphEdge> = contours
            .iter()
            .flat_map(|c| edges_of_contour(&c.xs, &c.ys, &c.on_curve, &c.touched, orientation_sign))
            .collect();
        // `edges_of_contour` walks each contour starting from wherever its
        // own rotation-invariant run boundary happens to fall, so the same
        // *set* of edges can still come out in a different *order* — and
        // every greedy, order-sensitive consumer below (`pair_stems`'s
        // stable sort-then-first-match, `snap_levels`'s own sequential
        // collision resolution, `apply_blue_zones`'s walk) would otherwise
        // break ties differently depending purely on where a contour
        // happens to start, not on its geometry. Sorting once here, by a
        // key that depends only on each edge's own geometry, makes every
        // one of those consumers deterministic from the edge *set* alone.
        edges.sort_by(|a, b| {
            a.y.total_cmp(&b.y)
                .then(a.x_min.total_cmp(&b.x_min))
                .then(a.x_max.total_cmp(&b.x_max))
                .then(ink_side_rank(a.side).cmp(&ink_side_rank(b.side)))
        });
        let levels = snap_stems_and_edges(&edges, scale_px_per_unit, outline.units_per_em as f32);
        // `Autohint` (#261 follow-up scope item 3) refines the stem pass's
        // own per-glyph rows onto font-wide alignment zones, when one was
        // actually supplied — see `apply_blue_zones`.
        match (mode, zones) {
            (HintingMode::Autohint, Some(zones)) => apply_blue_zones(
                &edges,
                levels,
                scale_px_per_unit,
                outline.units_per_em as f32,
                zones,
            ),
            _ => levels,
        }
    };

    // Pass 3: snap each contour's touched points to their glyph-wide level,
    // interpolate everything else, and write the result back into
    // `commands`.
    for contour in &contours {
        let hinted_ys = contour.apply_levels_and_interpolate(&levels);
        contour.write_back(&mut commands, &hinted_ys);
    }

    GlyphOutline {
        units_per_em: outline.units_per_em,
        ink_bounds: bounds_of(&commands),
        commands,
    }
}

// ---- `Full`: x-axis grid-fitting ---------------------------------------

/// `Full`'s own addition on top of `Normal`'s y-axis pass: grid-fit x the
/// same way, by transposing x/y, running the existing y-axis pipeline
/// (`hint_outline_with_zones` at `Normal`, no zones — blue zones are a
/// purely vertical, height-based concept with no x-axis analogue), then
/// transposing back and keeping only the result's x — `y_hinted`'s own y
/// is left exactly as that already-applied y-axis pass resolved it.
///
/// This pass's own grid-fit is relative to the glyph's own x origin, so it
/// only lands on an absolute device pixel if the pen x it's relative to
/// does too — `mikui-vector2d-wgpu`'s own `pack()` is what actually makes
/// that true: it snaps a `Full`-hinted glyph's pen x to the physical pixel
/// grid (via `PlacedSlugGlyph::snap_pen_x`, set by `place_slug_run`
/// whenever a run requests `Full`), unconditional on text size since
/// `Full`'s x-axis widths matter at every size — the x-axis counterpart of
/// `PlacedSlugGlyph::snap_baseline` (#261 review follow-up), which snaps
/// the y-axis baseline the same way for every hinted mode, not only
/// `Full`, and not only below #157 Phase 3's own small-text threshold.
fn hint_x_axis(y_hinted: &GlyphOutline, scale_px_per_unit: f32) -> GlyphOutline {
    let transposed = swap_xy(y_hinted);
    let x_hinted_transposed =
        hint_outline_with_zones(&transposed, scale_px_per_unit, HintingMode::Normal, None);
    let x_hinted = swap_xy(&x_hinted_transposed);

    let mut commands = y_hinted.commands.clone();
    for (dst, src) in commands.iter_mut().zip(x_hinted.commands.iter()) {
        match (dst, src) {
            (OutlineCommand::MoveTo { x, .. }, OutlineCommand::MoveTo { x: new_x, .. })
            | (OutlineCommand::LineTo { x, .. }, OutlineCommand::LineTo { x: new_x, .. }) => {
                *x = *new_x;
            }
            (
                OutlineCommand::QuadTo { cx, x, .. },
                OutlineCommand::QuadTo {
                    cx: new_cx,
                    x: new_x,
                    ..
                },
            ) => {
                *cx = *new_cx;
                *x = *new_x;
            }
            (OutlineCommand::Close, OutlineCommand::Close) => {}
            _ => unreachable!("swap_xy preserves command structure 1:1"),
        }
    }
    GlyphOutline {
        units_per_em: y_hinted.units_per_em,
        ink_bounds: bounds_of(&commands),
        commands,
    }
}

/// Swap every command's x/y (and a [`OutlineCommand::QuadTo`]'s cx/cy)
/// coordinate — [`hint_outline_with_zones`]'s own pipeline always grid-fits
/// "y" using "x" only for a stem's x-span overlap test; transposing in and
/// back out ([`hint_x_axis`]) reuses that exact pipeline to grid-fit x as a
/// genuinely independent pass, rather than duplicating it.
fn swap_xy(outline: &GlyphOutline) -> GlyphOutline {
    let commands: Vec<OutlineCommand> = outline
        .commands
        .iter()
        .map(|cmd| match *cmd {
            OutlineCommand::MoveTo { x, y } => OutlineCommand::MoveTo { x: y, y: x },
            OutlineCommand::LineTo { x, y } => OutlineCommand::LineTo { x: y, y: x },
            OutlineCommand::QuadTo { cx, cy, x, y } => OutlineCommand::QuadTo {
                cx: cy,
                cy: cx,
                x: y,
                y: x,
            },
            OutlineCommand::Close => OutlineCommand::Close,
        })
        .collect();
    GlyphOutline {
        units_per_em: outline.units_per_em,
        ink_bounds: bounds_of(&commands),
        commands,
    }
}

/// One slot in a contour's traversal-ordered point sequence: which command
/// index holds it, and whether it is a [`OutlineCommand::QuadTo`] control
/// point (`cy`) rather than the command's on-curve endpoint (`y`).
#[derive(Clone, Copy)]
struct PointSlot {
    command_index: usize,
    is_control: bool,
}

/// One contour's (`MoveTo ..= Close`-bounded) traversal-ordered point data —
/// gathered once per [`hint_outline`] call so touched heights can be
/// collected glyph-wide (see [`snap_levels`]) before any contour's points
/// are actually snapped or interpolated.
struct Contour {
    slots: Vec<PointSlot>,
    xs: Vec<f32>,
    ys: Vec<f32>,
    /// `on_curve[i]`: point `i` is a real on-curve point (a `MoveTo`/
    /// `LineTo`/`QuadTo` endpoint), not a `QuadTo` control point. Kept
    /// alongside `touched` (rather than only used transiently inside
    /// [`touched_on_curve`]) so `Normal`/`Full`/`Autohint`'s stem-pairing
    /// pass ([`edges_of_contour`]) can walk the same on-curve traversal
    /// order without recomputing it.
    on_curve: Vec<bool>,
    /// `touched[i]`: point `i` is an on-curve local y extremum relative to
    /// its nearest on-curve neighbours. Always `false` for an off-curve
    /// (control) point — see the module docs for why.
    touched: Vec<bool>,
}

impl Contour {
    /// Walk `commands` (one `MoveTo ..= Close`-bounded contour slice,
    /// starting at `base_index` within the outline's full command list) and
    /// collect its point sequence plus which on-curve points are touched.
    fn collect(commands: &[OutlineCommand], base_index: usize) -> Self {
        let mut slots = Vec::new();
        let mut xs = Vec::new();
        let mut ys = Vec::new();
        let mut on_curve = Vec::new();
        for (offset, cmd) in commands.iter().enumerate() {
            let command_index = base_index + offset;
            match *cmd {
                OutlineCommand::MoveTo { x, y } | OutlineCommand::LineTo { x, y } => {
                    slots.push(PointSlot {
                        command_index,
                        is_control: false,
                    });
                    xs.push(x);
                    ys.push(y);
                    on_curve.push(true);
                }
                OutlineCommand::QuadTo { cx, cy, x, y } => {
                    slots.push(PointSlot {
                        command_index,
                        is_control: true,
                    });
                    xs.push(cx);
                    ys.push(cy);
                    on_curve.push(false);
                    slots.push(PointSlot {
                        command_index,
                        is_control: false,
                    });
                    xs.push(x);
                    ys.push(y);
                    on_curve.push(true);
                }
                // `Close` carries no coordinates.
                OutlineCommand::Close => {}
            }
        }

        let touched = touched_on_curve(&xs, &ys, &on_curve);
        Self {
            slots,
            xs,
            ys,
            on_curve,
            touched,
        }
    }

    /// Snap this contour's touched points to their glyph-wide `levels`
    /// (built across every contour by [`hint_outline`]), then interpolate
    /// every untouched (and every off-curve) point between its two nearest
    /// touched neighbours — the same "interpolate untouched points" (IUP)
    /// rule TrueType bytecode hints apply.
    ///
    /// A point outside its anchors' original range ("overshoot", possible
    /// when a contour is not y-monotonic between two touched points) shifts
    /// by its nearer touched neighbour's own delta instead of extrapolating
    /// past it.
    fn apply_levels_and_interpolate(&self, levels: &[SnappedLevel]) -> Vec<f32> {
        let ys = &self.ys;
        let touched = &self.touched;
        let n = ys.len();
        let mut hinted = ys.clone();
        for i in 0..n {
            if touched[i] {
                let level = levels
                    .iter()
                    .find(|level| (level.original_y - ys[i]).abs() < COINCIDENT_EPSILON)
                    .expect(
                        "every touched point's y is one of the levels built from every \
                         contour's touched points",
                    );
                hinted[i] = level.snapped_y;
            }
        }
        if n == 0 || touched.iter().all(|&t| t) {
            return hinted;
        }

        let first_touched = touched.iter().position(|&t| t).expect(
            "not every point is touched (checked above), so at least one touched point exists",
        );
        let mut i = first_touched;
        loop {
            let mut j = (i + 1) % n;
            let gap_start = j;
            while !touched[j] {
                j = (j + 1) % n;
            }
            if j != gap_start || !touched[gap_start] {
                interpolate_gap(ys, &mut hinted, i, gap_start, j, touched[gap_start]);
            }
            if j == first_touched {
                break;
            }
            i = j;
        }
        hinted
    }

    /// Write `hinted_ys` (indexed the same way as `self.ys`/`self.slots`)
    /// back into `commands`' coordinate fields.
    fn write_back(&self, commands: &mut [OutlineCommand], hinted_ys: &[f32]) {
        for (slot, &new_y) in self.slots.iter().zip(hinted_ys) {
            match (&mut commands[slot.command_index], slot.is_control) {
                (OutlineCommand::MoveTo { y, .. }, false) => *y = new_y,
                (OutlineCommand::LineTo { y, .. }, false) => *y = new_y,
                (OutlineCommand::QuadTo { y, .. }, false) => *y = new_y,
                (OutlineCommand::QuadTo { cy, .. }, true) => *cy = new_y,
                // `self.slots` is built from the same match in `collect`,
                // over the same `commands` slice, with no mutation in
                // between — every entry names a command/field pair that
                // still holds a y-coordinate.
                _ => unreachable!("point slot no longer names a coordinate field"),
            }
        }
    }
}

/// Determine which **on-curve** points in one contour's traversal-ordered
/// `ys` are touched: a local y extremum relative to the contour's nearest
/// on-curve neighbours (cyclic, `>=`/`<=` both so a flat run of points at
/// the same extreme height are all touched together), skipping over any
/// off-curve control points that fall in between. An off-curve point is
/// never touched — only the on-curve points a real rasterizer actually
/// passes the outline through are candidates; a bare control point (e.g.
/// one of a small round dot's own construction points) can sit above or
/// below every on-curve point around it without the curve itself ever
/// reaching that height, so touching it directly can snap a feature to a
/// height nothing in the rendered outline actually has.
///
/// `emit_contour` closes a contour by re-emitting its own start point's
/// exact coordinates as one last on-curve `LineTo`/`QuadTo` before
/// `Close`, rather than leaving the implicit wrap-around to close it — and,
/// depending on which point in the raw `glyf` data it picked as the start,
/// that closing point can end up repeated more than once. Left in,
/// anything that walks `on_curve_indices` as a cyclic sequence sees each
/// repeat as if it were a second, genuinely separate vertex sitting right
/// next to the start, corrupting whatever that walk derives from the
/// start's own neighbours — [`touched_on_curve`]'s extrema detection (a
/// fourth 2026-12 review's own repro: Abel-Regular's '0' at 16px, `Normal`
/// — the inner bowl's symmetric left/right top points, both at font-unit
/// 1102 originally, end up 0.677px apart post-hint) and [`edges_of_contour`]'s
/// own edge-direction `dx` (a fifth 2026-12 review's own repro:
/// Abel-Regular's '*' at 10px, `Normal` — two copies of the same point
/// produce a `dx` of exactly zero, losing that edge's ink-side
/// classification and, with it, its stem pairing; the stem renders 3px
/// wide instead of the correct 2px) are both such walks. Pops every
/// trailing repeat of `on_curve_indices[0]`'s own coordinates off the back
/// of `on_curve_indices`, returning their original indices (only
/// [`touched_on_curve`] needs them, to give each one the exact same
/// touched status as the start they repeat — they're the same geometric
/// vertex and must end up at the same hinted height) — scoped to these two
/// `on_curve_indices`-based walks specifically, so the underlying
/// `OutlineCommand` stream and this contour's actual closure are
/// untouched.
///
/// A third site walks past the same kind of repeat independently: a
/// single-point extremum's neighbour search inside [`edges_of_contour`]
/// (a sixth 2026-12 review's own repro) steps over a repeat of the
/// contour's own start on the *raw* `xs`/`ys`/`on_curve` arrays, since it
/// needs the off-curve control points this helper's `on_curve_indices`
/// view has already filtered out.
fn drop_closing_repeats(on_curve_indices: &mut Vec<usize>, xs: &[f32], ys: &[f32]) -> Vec<usize> {
    let Some(&first) = on_curve_indices.first() else {
        return Vec::new();
    };
    let mut repeats = Vec::new();
    while on_curve_indices.len() > 1 {
        let last = *on_curve_indices.last().expect("checked len() > 1 above");
        if last == first || xs[last] != xs[first] || ys[last] != ys[first] {
            break;
        }
        repeats.push(last);
        on_curve_indices.pop();
    }
    repeats
}

/// `xs` is only used to confirm a trailing on-curve point truly duplicates
/// the contour's own start (see [`drop_closing_repeats`]) — the touch rule
/// itself stays y-only, so a caller hinting x (via [`swap_xy`]'s transpose)
/// gets the identical logic with the axes swapped.
fn touched_on_curve(xs: &[f32], ys: &[f32], on_curve: &[bool]) -> Vec<bool> {
    let n = ys.len();
    let mut touched = vec![false; n];
    let mut on_curve_indices: Vec<usize> = (0..n).filter(|&i| on_curve[i]).collect();
    if on_curve_indices.is_empty() {
        // Degenerate (shouldn't occur for a well-formed decoded outline —
        // `SfntFace::glyph_outline`'s `emit_contour` always synthesizes a
        // real on-curve point at an implied off-curve/off-curve midpoint),
        // but touching every point unconditionally is still a safe
        // fallback: no panic, hinting just can't do better than a no-op
        // here since there is no real anchor to interpolate between.
        return vec![true; n];
    }

    let repeats = drop_closing_repeats(&mut on_curve_indices, xs, ys);
    let first = on_curve_indices[0];
    let m = on_curve_indices.len();
    if m == 1 {
        touched[first] = true;
    } else {
        for (k, &idx) in on_curve_indices.iter().enumerate() {
            let prev = ys[on_curve_indices[(k + m - 1) % m]];
            let next = ys[on_curve_indices[(k + 1) % m]];
            let y = ys[idx];
            touched[idx] = (y >= prev && y >= next) || (y <= prev && y <= next);
        }
    }
    for repeat in repeats {
        touched[repeat] = touched[first];
    }
    touched
}

/// Two original y values within this many font units of each other are
/// treated as the same touched level (a flat edge's corner points, or
/// floating-point noise from the decoder) rather than two distinct, close
/// features. Font-unit, not pixel, scale: at any usual `units_per_em` this
/// is far below one device pixel even at the largest realistic text size.
const COINCIDENT_EPSILON: f32 = 1e-3;

// ---- `Normal`/`Full`/`Autohint`: stem pairing --------------------------
//
// `Light` snaps every touched height independently (see [`snap_levels`]).
// A stem or crossbar is really *two* touched edges a fixed distance apart,
// and independent rounding can snap both onto the same row — collapsing a
// thin feature — or leave one drifting relative to the other by up to a
// pixel's worth of rounding error even when neither collapses. Pairing
// touched edges into stems and snapping each pair's *width* as a unit
// (never less than one device pixel) is the real fix; this section is the
// from-scratch (no external shaping/hinting crate — see the module's own
// "own the stack" note) geometry that makes a pairing possible at all:
// which side of a touched edge carries ink, and which edges overlap in x
// closely enough to plausibly be the same stem.

/// Whether ink sits directly above or directly below a touched edge — i.e.
/// whether the edge is the *bottom* of a solid feature (ink above) or the
/// *top* of one (ink below).
///
/// A "local max of y is always a ceiling (ink below), local min is always a
/// floor" rule looks tempting but is **wrong** for anything but an isolated
/// convex bump — verified empirically against the real Abel-Regular face's
/// own 'H': its single, simply-connected contour folds back on itself far
/// enough that the crossbar's bottom edge (y=655, a *local max* of the
/// immediate on-curve neighbour sequence — see [`touched_on_curve`]) has
/// ink **above** it, and the crossbar's top edge (y=778, a *local min* of
/// that same sequence) has ink **below** it — the opposite of what the
/// naive rule predicts. The reliable signal is the OpenType outline
/// convention instead: ink is always on the right-hand side of the
/// direction of travel (true for both solid/outer and hole/inner contours —
/// a hole's own travel direction is reversed from its enclosing solid's, so
/// "ink on the right" still holds for both). See [`classify_ink_side`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum InkSide {
    /// Ink sits above this edge — the edge is the *bottom* of a feature.
    Above,
    /// Ink sits below this edge — the edge is the *top* of a feature.
    Below,
}

/// An arbitrary but fixed total order over `Option<InkSide>` (`InkSide`
/// itself isn't `Ord`) — used only to make sorting a glyph's own
/// [`GlyphEdge`]s by geometry fully deterministic when two edges otherwise
/// tie on `y`/`x_min`/`x_max`.
fn ink_side_rank(side: Option<InkSide>) -> u8 {
    match side {
        None => 0,
        Some(InkSide::Above) => 1,
        Some(InkSide::Below) => 2,
    }
}

/// Classify a touched edge's ink side from `dx` — its own direction of
/// travel along x (see [`edges_of_contour`] for how `dx` is derived for a
/// flat run vs. a single-point corner extremum) — and `orientation_sign`,
/// this glyph's own dominant winding sign ([`signed_area`], summed across
/// every contour: a solid contour's larger magnitude dominates a hole's).
///
/// In y-up coordinates, "ink on the right of the direction of travel"
/// (confirmed empirically against Abel-Regular — see [`InkSide`]'s own
/// docs) means: travelling in `+x` has `-y` (down) on its right, so a
/// positive `dx` edge has ink **below**; travelling in `-x` has `+y` (up)
/// on its right, so a negative `dx` edge has ink **above**. That mapping
/// assumes the *dominant* (usually outer/solid) contour winds the same way
/// Abel-Regular's does (negative `signed_area` — clockwise in y-up); a font
/// using the opposite convention throughout (`orientation_sign > 0.0`)
/// flips it. Returns `None` when `dx` is too small to trust as a
/// horizontal-ish edge at all (a near-vertical stem side, not a candidate
/// stem top/bottom).
fn classify_ink_side(dx: f32, orientation_sign: f32) -> Option<InkSide> {
    const MIN_DX_UNITS: f32 = 1e-3;
    if dx.abs() < MIN_DX_UNITS {
        return None;
    }
    let reversed = orientation_sign > 0.0;
    let positive_dx_means_ink_below = !reversed;
    Some(if (dx > 0.0) == positive_dx_means_ink_below {
        InkSide::Below
    } else {
        InkSide::Above
    })
}

/// Signed area of a closed polygon over `(xs, ys)` via the shoelace formula
/// — positive for a counter-clockwise traversal, negative for clockwise, in
/// a standard x-right/y-up frame. Off-curve control points are included as
/// if they were straight vertices rather than curve-fitted exactly; this
/// only has to get the *sign* right; a control point's own small deviation
/// from its curve's chord essentially never flips that for a real glyph
/// contour. Used to detect this glyph's own dominant winding convention —
/// see [`classify_ink_side`].
fn signed_area(xs: &[f32], ys: &[f32]) -> f32 {
    let n = xs.len();
    if n < 3 {
        return 0.0;
    }
    let mut sum = 0.0;
    for i in 0..n {
        let j = (i + 1) % n;
        sum += xs[i] * ys[j] - xs[j] * ys[i];
    }
    sum / 2.0
}

/// One touched edge, glyph-wide: a maximal run of same-height touched
/// on-curve points from one contour, in that contour's own traversal order,
/// with the x-span it covers and (when determinable) which side carries ink.
#[derive(Clone, Copy)]
struct GlyphEdge {
    y: f32,
    x_min: f32,
    x_max: f32,
    side: Option<InkSide>,
}

/// Build one contour's [`GlyphEdge`]s from its already-computed `touched`
/// flags.
///
/// Walks the contour's on-curve points starting from a genuine run
/// boundary — a point whose predecessor, in traversal order, is either
/// untouched or touched at a measurably different height — specifically so
/// a touched run that straddles the contour's own start/end point in
/// traversal order is still seen as the one contiguous run it really is,
/// rather than split across the seam into two separate (and each
/// individually narrower, sometimes zero-width) edges — the obvious
/// alternative, a fixed start at index 0, would need a separate
/// wraparound-merge step instead; this rotation sidesteps that case
/// entirely, and — unlike only ever rotating to a *non-touched* point —
/// stays invariant under rotating the very same contour to start at a
/// different one of its own touched vertices (a sixth 2026-12 review's own
/// repro: Abel's `'H'`, where every on-curve point is touched, so the old
/// "find a non-touched point, else index 0" rule always fell back to index
/// 0 regardless of the contour's own actual start — splitting whichever
/// run happened to straddle that fixed index purely as an artifact of
/// traversal order, with no real geometry behind it). A contour whose
/// every on-curve point sits at the same height (no boundary exists at
/// all — only possible for a degenerate flat contour) falls back to
/// starting at index 0, same as before.
///
/// This only makes the *set* of edges a contour produces rotation-
/// invariant — their *order* within it still depends on where the walk
/// started. Every order-sensitive consumer downstream (stem pairing,
/// level snapping, blue-zone matching) is made invariant separately, by
/// sorting the glyph-wide edge list once by pure geometry right after
/// collecting it (see the call site in `hint_outline_with_zones`).
///
/// Drops a trailing repeat of the contour's own start before walking (see
/// [`drop_closing_repeats`]) — left in, a flat run ending at the repeat
/// pairs it with the start it repeats, and the two share one coordinate,
/// so the run's own `dx` comes out zero and its ink side unclassifiable.
fn edges_of_contour(
    xs: &[f32],
    ys: &[f32],
    on_curve: &[bool],
    touched: &[bool],
    orientation_sign: f32,
) -> Vec<GlyphEdge> {
    let mut on_curve_indices: Vec<usize> = (0..ys.len()).filter(|&i| on_curve[i]).collect();
    drop_closing_repeats(&mut on_curve_indices, xs, ys);
    let m = on_curve_indices.len();
    if m == 0 {
        return Vec::new();
    }
    let start = (0..m)
        .find(|&i| {
            let cur = on_curve_indices[i];
            let prev = on_curve_indices[(i + m - 1) % m];
            !touched[cur] || !touched[prev] || (ys[cur] - ys[prev]).abs() >= COINCIDENT_EPSILON
        })
        .unwrap_or(0);
    let seq: Vec<usize> = (0..m).map(|i| on_curve_indices[(start + i) % m]).collect();

    let mut edges = Vec::new();
    let mut k = 0usize;
    while k < m {
        if !touched[seq[k]] {
            k += 1;
            continue;
        }
        let mut run_end = k;
        while run_end + 1 < m
            && touched[seq[run_end + 1]]
            && (ys[seq[run_end + 1]] - ys[seq[k]]).abs() < COINCIDENT_EPSILON
        {
            run_end += 1;
        }
        let run = &seq[k..=run_end];
        let mut x_min = run.iter().map(|&i| xs[i]).fold(f32::INFINITY, f32::min);
        let mut x_max = run.iter().map(|&i| xs[i]).fold(f32::NEG_INFINITY, f32::max);
        if run.len() == 1 {
            // A smooth curve's own extremum (a horizontal tangent point) is
            // a single on-curve point with no x-span of its own — but two
            // such extrema that are conceptually "the same stroke edge"
            // (an 'O'’s inner vs. outer top, say) essentially never land on
            // the exact same x, unlike two straight edges' shared corner.
            // Extend to any immediately adjacent off-curve control point
            // still at this same height, which is what that tangent
            // actually looks like in the raw outline, so the overlap check
            // below has a real span to compare against instead of a single
            // x value.
            let full_len = xs.len();
            let idx = run[0];
            let contour_start = on_curve_indices.first().copied();
            let start_xy = contour_start.map(|first| (xs[first], ys[first]));
            // The raw array slot immediately adjacent to `idx` is only its
            // true geometric neighbour (a real off-curve control point, or
            // nothing) when it isn't itself a literal repeat of the
            // contour's own start — walking past the dropped repeat(s)
            // keeps this rotation-invariant: which point ends up adjacent
            // to the contour's own seam depends only on where the contour
            // happens to start, not on its actual geometry.
            for dir in [-1i64, 1] {
                let mut pos = idx;
                for _ in 0..full_len {
                    pos = ((pos as i64 + dir).rem_euclid(full_len as i64)) as usize;
                    if pos == idx {
                        break;
                    }
                    let is_repeat_of_start = contour_start != Some(pos)
                        && start_xy.is_some_and(|(sx, sy)| {
                            on_curve[pos] && xs[pos] == sx && ys[pos] == sy
                        });
                    if is_repeat_of_start {
                        continue;
                    }
                    if !on_curve[pos] && (ys[pos] - ys[idx]).abs() < COINCIDENT_EPSILON {
                        x_min = x_min.min(xs[pos]);
                        x_max = x_max.max(xs[pos]);
                    }
                    break;
                }
            }
        }
        let dx = if run.len() >= 2 {
            xs[*run.last().expect("run is non-empty: k..=run_end")] - xs[run[0]]
        } else {
            let prev = seq[(k + m - 1) % m];
            let next = seq[(run_end + 1) % m];
            xs[next] - xs[prev]
        };
        edges.push(GlyphEdge {
            y: ys[seq[k]],
            x_min,
            x_max,
            side: classify_ink_side(dx, orientation_sign),
        });
        k = run_end + 1;
    }
    edges
}

/// Two touched edges paired into one stem, to be snapped to the pixel grid
/// as a unit (see [`snap_stems_and_edges`]) rather than independently.
struct Stem {
    bottom_y: f32,
    top_y: f32,
}

/// Maximum stem width a pairing is allowed to span, as a fraction of the
/// font's own em square — generous enough for any real stem, crossbar, or
/// serif, but well short of a glyph's own full-height strokes (e.g. 'H'’s
/// two legs, baseline to cap-height) so those never pair with each other.
const MAX_STEM_WIDTH_EM_FRACTION: f32 = 0.3;

/// Pair `edges` (glyph-wide, every contour's [`GlyphEdge`]s pooled — mirrors
/// [`snap_levels`]'s own glyph-wide pooling, for the same cross-contour
/// coupling reason) into [`Stem`]s: a `side == Above` edge (a feature's
/// bottom) paired with the nearest-by-width `side == Below` edge (a
/// feature's top) that lies above it, overlaps it in x, and is no wider
/// than [`MAX_STEM_WIDTH_EM_FRACTION`] of `units_per_em`. Returns the paired
/// stems plus the indices of every edge that didn't pair (an edge with no
/// determinable [`InkSide`], one with no eligible partner at all, or one
/// whose only eligible partners were already claimed by a closer match).
///
/// Greedy by ascending bottom-edge height, nearest-width-first: real glyphs
/// essentially never have ambiguous, overlapping stem candidates, so a more
/// elaborate globally-optimal matching isn't worth the complexity here.
fn pair_stems(edges: &[GlyphEdge], units_per_em: f32) -> (Vec<Stem>, Vec<usize>) {
    let max_width = units_per_em * MAX_STEM_WIDTH_EM_FRACTION;
    let mut used = vec![false; edges.len()];

    let mut bottoms: Vec<usize> = (0..edges.len())
        .filter(|&i| edges[i].side == Some(InkSide::Above))
        .collect();
    bottoms.sort_by(|&a, &b| {
        edges[a]
            .y
            .partial_cmp(&edges[b].y)
            .expect("font-unit coordinates are never NaN")
    });

    let mut stems = Vec::new();
    for bi in bottoms {
        if used[bi] {
            continue;
        }
        let mut best: Option<(usize, f32)> = None;
        for ti in 0..edges.len() {
            if used[ti] || edges[ti].side != Some(InkSide::Below) {
                continue;
            }
            let width = edges[ti].y - edges[bi].y;
            if width <= 0.0 || width > max_width {
                continue;
            }
            // A smooth curve's own extremum is a single point
            // (`run.len() == 1` in `edges_of_contour`) with no x-span of
            // its own to strictly overlap anything — `edges_of_contour`
            // now extends such a point to any adjacent off-curve control
            // point still at its own height before this ever runs, so a
            // genuinely matching pair (an 'O'’s inner vs. outer top, say)
            // already has a real span by the time it gets here.
            let overlaps = edges[bi].x_min < edges[ti].x_max && edges[ti].x_min < edges[bi].x_max;
            if !overlaps {
                continue;
            }
            if best.is_none_or(|(_, best_width)| width < best_width) {
                best = Some((ti, width));
            }
        }
        if let Some((ti, _)) = best {
            used[bi] = true;
            used[ti] = true;
            stems.push(Stem {
                bottom_y: edges[bi].y,
                top_y: edges[ti].y,
            });
        }
    }
    let unpaired: Vec<usize> = (0..edges.len()).filter(|&i| !used[i]).collect();
    (stems, unpaired)
}

/// Build the glyph-wide snapped-level table for `Normal`/`Full`/`Autohint`
/// modes (see [`hint_outline`]).
///
/// Every touched edge, the glyph's own pinned baseline/cap-height included,
/// first resolves through exactly [`snap_levels`]'s own pin + local
/// collision-avoidance rule — the same one `Light` uses, unchanged.
/// [`pair_stems`] then groups edges into [`Stem`]s purely to decide which
/// *pairs* get a chance at the refinement below; nothing bypasses the pass
/// above.
///
/// For each stem whose baseline resolution didn't already preserve its true
/// width as a whole number of device pixels (`max(1, round(width_px))`),
/// refinement proposes moving exactly one side, holding the other fixed as
/// the anchor:
/// - Both ends pinned (a single full-height bar) has nothing safe to
///   propose.
/// - If exactly one end is this glyph's own pinned baseline or cap-height
///   (see `snap_levels`'s own docs for why that pin exists), that end is
///   always the anchor and is never the one moved — moving it would reopen
///   the cross-glyph cap-height drift the pin exists to prevent.
/// - Otherwise, whichever end the baseline pass actually resolved to a real
///   row anchors (bottom preferred when both did, matching `Light`'s own
///   baseline-up bias); if neither did, the whole stem is proposed as a
///   unit instead, both ends shifting together by the same whole number of
///   pixels.
///
/// A stem outranks a plain unpaired point for a contested row — if the
/// anchored move's target row is held by a level that is neither a pin nor
/// another stem's own edge, relocating that occupant to a nearby free row
/// is part of the same proposal — but every proposal is *validated* before
/// being kept: it is applied to a scratch copy of the level table and
/// checked with [`proposal_keeps_invariants`], which re-runs the exact
/// collapse/inversion contract [`hint_outline`]'s own regression tests
/// enforce, restricted to the levels the proposal touched. The first
/// candidate (anchored move, each eviction-relocation distance in turn,
/// then raw as a last resort; for the unit-placement case, each shift
/// distance in turn) that validates is kept; if none does, the stem is left
/// exactly as the baseline pass resolved it. This is deliberately black-box
/// safe: no part of the proposal logic needs to reason about *why* a move
/// might be unsafe, because every candidate is checked against the same
/// contract the rest of this module is held to.
fn snap_stems_and_edges(
    edges: &[GlyphEdge],
    scale_px_per_unit: f32,
    units_per_em: f32,
) -> Vec<SnappedLevel> {
    if edges.is_empty() {
        return Vec::new();
    }
    let min_y = edges.iter().map(|e| e.y).fold(f32::INFINITY, f32::min);
    let max_y = edges.iter().map(|e| e.y).fold(f32::NEG_INFINITY, f32::max);
    let is_pinned_extreme =
        |y: f32| (y - min_y).abs() < COINCIDENT_EPSILON || (y - max_y).abs() < COINCIDENT_EPSILON;

    let (stems, _unpaired) = pair_stems(edges, units_per_em);
    // Every y belonging to some stem's own bottom or top edge — used below
    // to tell an "unpaired" occupant (eligible for relocation when a stem
    // needs its row) from another stem's own edge (never relocated this
    // way).
    let stem_ys: std::collections::HashSet<u32> = stems
        .iter()
        .flat_map(|s| [s.bottom_y.to_bits(), s.top_y.to_bits()])
        .collect();

    // Every touched edge, stem members and pins alike, resolves through
    // exactly the same pin + local collision-avoidance rule `Light` always
    // uses. This is what makes the refinement below safe to *propose*
    // against — every stem already has a fully-resolved, collision-free
    // position on both ends before any width-preservation is attempted.
    let all_ys: Vec<f32> = edges.iter().map(|e| e.y).collect();
    let mut levels = snap_levels(&all_ys, scale_px_per_unit);

    // A level's own snapped position lands on an exact integer row only
    // when `snap_levels` actually resolved it to one; its give-up fallback
    // is the point's raw, generally-non-integer position. This is only a
    // proxy for "did this edge get a real row" (a give-up could coincide
    // with an integer by chance), but every candidate this proxy leads to
    // is validated before being kept, so a wrong guess here costs nothing
    // beyond a missed improvement.
    let is_real_row = |px: f32| (px - px.round()).abs() < 1e-3;
    let row_is_free = |row_px: f32, levels: &[SnappedLevel], scale: f32, exclude: usize| -> bool {
        !levels
            .iter()
            .enumerate()
            .any(|(i, level)| i != exclude && (level.snapped_y * scale - row_px).abs() < 0.5)
    };
    let is_evictable = |y: f32| !is_pinned_extreme(y) && !stem_ys.contains(&y.to_bits());

    let find_idx = |levels: &[SnappedLevel], y: f32| {
        levels
            .iter()
            .position(|l| (l.original_y - y).abs() < COINCIDENT_EPSILON)
    };
    let Some(min_row_px) =
        find_idx(&levels, min_y).map(|i| levels[i].snapped_y * scale_px_per_unit)
    else {
        return levels;
    };
    let Some(max_row_px) =
        find_idx(&levels, max_y).map(|i| levels[i].snapped_y * scale_px_per_unit)
    else {
        return levels;
    };

    // Every candidate relocation for an evicted occupant, nearest first,
    // bounded the same way the unit-placement search below is, with the
    // occupant's own raw position as the final, always-available fallback.
    let eviction_candidates = |levels: &[SnappedLevel], occ_idx: usize| -> Vec<f32> {
        let vacated_px = levels[occ_idx].snapped_y * scale_px_per_unit;
        let mut out = Vec::new();
        for step in 1..=8 {
            for &dir in &[1.0_f32, -1.0] {
                let candidate = vacated_px + dir * step as f32;
                if candidate >= min_row_px && candidate <= max_row_px {
                    out.push(candidate);
                }
            }
        }
        out.push(levels[occ_idx].original_y * scale_px_per_unit);
        out
    };

    // Every candidate for moving `target_idx` to `target_px`: if the row is
    // already free, the move alone; if held by an evictable occupant, one
    // candidate per eviction-relocation choice (move plus relocation
    // together); otherwise no candidate at all.
    let move_candidates =
        |levels: &[SnappedLevel], target_idx: usize, target_px: f32| -> Vec<Vec<(usize, f32)>> {
            if row_is_free(target_px, levels, scale_px_per_unit, target_idx) {
                return vec![vec![(target_idx, target_px)]];
            }
            let Some(occ_idx) = levels.iter().enumerate().position(|(i, level)| {
                i != target_idx && (level.snapped_y * scale_px_per_unit - target_px).abs() < 0.5
            }) else {
                return Vec::new();
            };
            if !is_evictable(levels[occ_idx].original_y) {
                return Vec::new();
            }
            eviction_candidates(levels, occ_idx)
                .into_iter()
                .map(|occ_px| vec![(target_idx, target_px), (occ_idx, occ_px)])
                .collect()
        };

    for stem in &stems {
        let width_px = (stem.top_y - stem.bottom_y) * scale_px_per_unit;
        let snapped_width_px = width_px.round().max(1.0);

        let Some(bottom_idx) = find_idx(&levels, stem.bottom_y) else {
            continue;
        };
        let Some(top_idx) = find_idx(&levels, stem.top_y) else {
            continue;
        };

        let bottom_px = levels[bottom_idx].snapped_y * scale_px_per_unit;
        let top_px = levels[top_idx].snapped_y * scale_px_per_unit;
        if (top_px - bottom_px - snapped_width_px).abs() < 1e-3 {
            continue; // already exactly right, nothing to refine
        }

        let bottom_is_pin = is_pinned_extreme(stem.bottom_y);
        let top_is_pin = is_pinned_extreme(stem.top_y);

        let candidates: Vec<Vec<(usize, f32)>> = if bottom_is_pin && top_is_pin {
            // Both ends are this glyph's own baseline and cap-height (a
            // single full-height bar is the only shape that pairs this
            // way) — neither can ever be the side moved.
            Vec::new()
        } else if bottom_is_pin {
            move_candidates(&levels, top_idx, bottom_px + snapped_width_px)
        } else if top_is_pin {
            move_candidates(&levels, bottom_idx, top_px - snapped_width_px)
        } else if is_real_row(bottom_px) {
            move_candidates(&levels, top_idx, bottom_px + snapped_width_px)
        } else if is_real_row(top_px) {
            move_candidates(&levels, bottom_idx, top_px - snapped_width_px)
        } else {
            // Neither end resolved to a real row in the baseline pass:
            // propose the whole stem as a unit, both ends shifting
            // together by the same whole number of pixels, bounded
            // strictly within the glyph's own already-resolved
            // baseline/cap-height rows — no eviction here, only a
            // genuinely free pair of rows is ever proposed.
            let natural_bottom_px = (stem.bottom_y * scale_px_per_unit).round();
            let in_bounds = |px: f32| px >= min_row_px && px <= max_row_px;
            let mut out = Vec::new();
            for step in 0..=8 {
                for &dir in &[1.0_f32, -1.0] {
                    if step == 0 && dir < 0.0 {
                        continue;
                    }
                    let candidate_bottom = natural_bottom_px + dir * step as f32;
                    let candidate_top = candidate_bottom + snapped_width_px;
                    if in_bounds(candidate_bottom) && in_bounds(candidate_top) {
                        out.push(vec![
                            (bottom_idx, candidate_bottom),
                            (top_idx, candidate_top),
                        ]);
                    }
                }
            }
            out
        };

        for candidate in &candidates {
            let mut trial = levels.clone();
            for &(idx, px) in candidate {
                trial[idx].snapped_y = px / scale_px_per_unit;
            }
            let moved: Vec<usize> = candidate.iter().map(|&(idx, _)| idx).collect();
            if proposal_keeps_invariants(&levels, &trial, scale_px_per_unit, &moved) {
                levels = trial;
                break;
            }
        }
        // If no candidate validated, the stem is left exactly as the
        // baseline pass resolved it.
    }
    levels
}

/// Would adopting `trial` in place of `levels` collapse or invert the gap
/// between any pair of levels that was more than [`MERGE_DISTANCE_PX`]
/// apart in its *original* position — the same contract
/// [`hint_outline`]'s own regression tests enforce for every mode,
/// restricted here to pairs touching one of `moved` (the indices a
/// candidate proposal actually changed), since those are the only pairs a
/// proposal could have broken. `original_y` never changes between `levels`
/// and `trial` (only `snapped_y` does), so either table's `original_y`
/// gives the same answer for which pairs are in scope at all.
fn proposal_keeps_invariants(
    levels: &[SnappedLevel],
    trial: &[SnappedLevel],
    scale_px_per_unit: f32,
    moved: &[usize],
) -> bool {
    for &i in moved {
        for j in 0..levels.len() {
            if j == i {
                continue;
            }
            let orig_gap_px = (levels[i].original_y - levels[j].original_y) * scale_px_per_unit;
            if orig_gap_px.abs() <= MERGE_DISTANCE_PX {
                continue;
            }
            let trial_gap_px = (trial[i].snapped_y - trial[j].snapped_y) * scale_px_per_unit;
            if orig_gap_px.signum() != trial_gap_px.signum() || trial_gap_px.abs() <= 0.1 {
                return false;
            }
        }
    }
    true
}

/// Two distinct touched heights within this many **device pixels** of each
/// other (measured between their original, unsnapped positions) are the
/// same visual feature — an overshoot a fraction of a pixel off some other
/// zone, or a near-tangent curve pair — and are merged onto one shared
/// pixel row rather than forced apart by [`snap_levels`]'s minimum-
/// separation rule. Collapsing a genuine overshoot onto the row its base
/// zone already occupies is what makes hinted text look *crisper*; forcing
/// it onto its own separate row instead is the opposite effect. Chosen well
/// below the ~0.54px gap Abel-Regular's real 'H' crossbar needs kept open
/// (see [`snap_levels`]'s own doc comment) so a genuine thin stroke is
/// never merged away.
const MERGE_DISTANCE_PX: f32 = 0.3;

/// One touched height, before and after snapping.
#[derive(Clone, Copy)]
struct SnappedLevel {
    original_y: f32,
    snapped_y: f32,
}

/// Snap every distinct touched height across a *whole glyph* (every
/// contour's touched points pooled together — see [`hint_outline`]'s own
/// doc comment for why this must happen before any single contour is
/// snapped) to the pixel grid, in ascending order:
///
/// - Two touched heights within [`MERGE_DISTANCE_PX`] of each other (in
///   their original, unsnapped positions) are the same feature and share
///   one snapped row.
/// - The lowest and the highest distinct height are **pinned** to their own
///   independently-rounded row, always, never moved: across every glyph in
///   a run at a given size, these stand in for the baseline and the
///   cap-height/ascender a real hinter would read from font-wide metrics,
///   and letting one glyph's alone drift (the very thing an earlier version
///   of this function did — see its own history) puts that glyph's top or
///   bottom on a different row than every other glyph's, which is a worse,
///   more visible regression than the thin-stroke collapse this function
///   exists to prevent: it makes a whole line of hinted text look uneven
///   rather than crisper.
/// - Every other (non-pinned) height starts at its own independently
///   rounded row too. A placement for cluster `i` **fits** when, against
///   every *other* cluster `j`'s own effective position (its resolved row
///   if it has one, or its own raw, unsnapped position otherwise), it
///   keeps the glyph's original ascending order and stays more than 0.1
///   device pixels away — checked against the whole glyph, not just an
///   immediate neighbour: a check that only looks one neighbour at a time
///   can still let a move land on the wrong side of, or collapse against,
///   a cluster two or more steps away (the real bug a 2026-12 review
///   caught: Lato-Regular 'Z' at 9px correctly avoided colliding with its
///   far neighbour while inverting against its immediate one).
/// - Two adjacent heights that land on the very same row get resolved
///   **locally** first: move whichever side of the pair isn't pinned one
///   row away from the collision, committing the move only if it still
///   fits. If neither direction fits, this function gives up on
///   separating this one pair for now: the non-pinned side(s) become
///   unresolved, falling back to their own raw position unless a later
///   step below finds them a home — never ripples into pushing every
///   other level in the glyph off its own independently-correct position,
///   unlike forcing either side onto *some* row would. This only ever
///   triggers for a detail-heavy glyph with a long run of touched heights
///   each closer together than one device pixel (common at very small
///   sizes — e.g. Abel-Regular's 'B' at 8px has 9 touched levels inside a
///   ~5.6px total span, too many to each get a full pixel row without
///   inflating the glyph's rendered height well past 'H'’s own,
///   pinned-consistent height).
/// - Every still-unresolved give-up is then revisited: its *feasible
///   interval* — the whole range of positions that would `fit` it against
///   everyone else's current effective position, not just one or two
///   sampled candidates — is computed directly, and the point in it
///   closest to this cluster's own raw position is committed. A give-up
///   whose own raw already fits keeps it unchanged (raw is always inside
///   its own feasible interval in that case). When no feasible interval
///   exists at all, whichever neighbour is actually standing in the way
///   gets demoted back to its own give-up state, so either side can find a
///   fit once the conflict is gone; this revisit repeats until a full pass
///   makes no further change, bounded the same way the local collision
///   pass above is. One known imprecision this leaves: when the
///   non-pinned side of a give-up pair sits next to a *pinned* height
///   instead of another non-pinned one, the pinned side has already moved
///   by its own independent rounding but the give-up side may not have
///   moved at all — so the pair's rendered gap can differ from its
///   original, pre-hint gap by up to the pinned side's own rounding error
///   (at most half a device pixel), thinning or thickening that one
///   feature slightly rather than reproducing it exactly.
/// - A give-up can still come up empty above not because the glyph has no
///   room anywhere, but because a whole *run* of several consecutive
///   give-ups is squeezed between two fixed anchors (a pin, or a cluster
///   the step above did resolve) that between them hold enough combined
///   room for the run, just not for any one give-up checked against the
///   others one at a time (a pin's own independent rounding can undercut
///   its very next, otherwise-unrelated neighbour's raw position badly
///   enough to crowd out several levels behind it at once). Any such
///   maximal run gets spread evenly across the room between its bounding
///   anchors when that combined room is enough for the whole run with
///   margin to spare — trading exact shape for guaranteed separation,
///   rather than leaving every member of the run to fail individually and
///   fall through to the plain-tie backstop below.
/// - As a final safety net, the whole axis is validated at once —
///   against every pair, not just adjacent ones — before this function
///   trusts any of what the passes above produced: every pair with a
///   genuine (above-[`MERGE_DISTANCE_PX`]) original gap must still have
///   the right sign and more than 0.1 device pixels between them. When
///   that holds, the result stands. When it doesn't — typically only a
///   detail-heavy glyph with nowhere left to put a whole chain of
///   features even after run-spreading, or a pin whose own rounding
///   leaves genuinely no room — *every* cluster on this axis falls back
///   to its own raw, unsnapped position instead of patching just the bad
///   pair: raw-vs-raw always satisfies this same rule (distinct cluster
///   anchors are always more than `MERGE_DISTANCE_PX` apart to begin
///   with, and scaling preserves order), so this is the one fallback that
///   can never collapse or invert, at the cost of giving up every
///   integer-row snap this glyph earned at this size instead of just the
///   one pair that didn't fit.
///
/// Every [`HintingMode`] that isn't `None` resolves every touched edge
/// through this function first, pins included — [`HintingMode::Light`]
/// stops there; `Normal`/`Full`/`Autohint` go on to refine stem pairs on
/// top of this same baseline in [`snap_stems_and_edges`], which can
/// propose moving a non-pinned edge's row but validates every proposal
/// against the exact collapse/inversion contract this function's own
/// collision avoidance enforces, so a stem's refinement can only ever
/// improve on what this function already resolved, never regress it.
///
/// Rounding every touched point in isolation is correct for an isolated
/// extremum, but a stem/stroke is defined by *two* touched edges (its top
/// and bottom, or left and right) a fixed distance apart — Abel-Regular's
/// 'H' crossbar, scaled to 9px, has its two edges 0.54px apart; independent
/// rounding sends both to the same row and the crossbar vanishes entirely,
/// which is a visible regression, not a crisper glyph. Two edges already a
/// full device pixel or more apart are never affected by the push (only by
/// the merge step, and only when they're *closer* than
/// [`MERGE_DISTANCE_PX`]), so this only changes behaviour for genuinely
/// thin or genuinely coincident features — the two cases that actually
/// need it.
fn snap_levels(ys_touched: &[f32], scale_px_per_unit: f32) -> Vec<SnappedLevel> {
    let mut distinct: Vec<f32> = Vec::new();
    for &y in ys_touched {
        if !distinct
            .iter()
            .any(|&l: &f32| (l - y).abs() < COINCIDENT_EPSILON)
        {
            distinct.push(y);
        }
    }
    distinct.sort_by(|a, b| {
        a.partial_cmp(b)
            .expect("font-unit coordinates are never NaN")
    });

    // Cluster distinct heights within `MERGE_DISTANCE_PX` of each other —
    // each cluster becomes exactly one snapped row. Compared against the
    // cluster's own *anchor* (its first, lowest member), not its most
    // recently added one: comparing against the last-added point lets a
    // chain of several points, each within the threshold of its immediate
    // neighbour, transitively merge a run whose two ends are farther apart
    // than `MERGE_DISTANCE_PX` — found against the real Abel-Regular face
    // ('B' at 8px has exactly such a three-point chain whose own endpoints
    // are a genuine ~0.48px apart, well above the threshold, but which
    // last-added-point clustering merged into a single row anyway).
    let mut clusters: Vec<Vec<f32>> = Vec::new();
    for y in distinct {
        let merges_with_anchor = clusters
            .last()
            .and_then(|cluster: &Vec<f32>| cluster.first())
            .is_some_and(|&anchor_y| (y - anchor_y) * scale_px_per_unit <= MERGE_DISTANCE_PX);
        if merges_with_anchor {
            clusters.last_mut().expect("just checked non-empty").push(y);
        } else {
            clusters.push(vec![y]);
        }
    }

    let n = clusters.len();
    if n == 0 {
        return Vec::new();
    }
    // Each cluster's own independently-rounded row, before any collision
    // resolution — `pinned(k)` (the lowest/highest cluster) always keeps
    // this value.
    let natural: Vec<f32> = clusters
        .iter()
        .map(|cluster| (cluster[0] * scale_px_per_unit).round())
        .collect();
    let pinned = |k: usize| k == 0 || k == n - 1;

    // `Some(px)`: resolved to this integer device-pixel row. `None`:
    // resolution gave up — this cluster instead keeps its own original,
    // unsnapped position (applied when `assigned` is read back below).
    let mut assigned: Vec<Option<f32>> = natural.iter().copied().map(Some).collect();

    // Would placing cluster `i` at device-pixel position `px` keep this
    // glyph's own original ascending order against every *other* cluster,
    // and avoid collapsing a pair that was never meant to merge (two
    // distinct clusters are always more than `MERGE_DISTANCE_PX` apart in
    // their original, unsnapped positions — the clustering step above
    // already merged anything closer) to within 0.1 device pixels — the
    // same tolerance [`proposal_keeps_invariants`] and this function's own
    // regression tests use. Checked against every other cluster's own
    // *effective* position (its resolved row if it has one, or its own
    // raw, unsnapped position otherwise) — not just one immediate
    // neighbour: a check that only looks one neighbour at a time (this
    // function's own collision-avoidance and give-up-reanchor logic,
    // before a 2026-12 review) can still let a move or reanchor land on
    // the wrong side of, or collapse against, a cluster two or more steps
    // away, which neither of those narrower checks could see.
    let fits = |assigned: &[Option<f32>], i: usize, px: f32| -> bool {
        for (j, cluster_j) in clusters.iter().enumerate() {
            if j == i {
                continue;
            }
            let orig_gap_px = (clusters[i][0] - cluster_j[0]) * scale_px_per_unit;
            if orig_gap_px.abs() <= MERGE_DISTANCE_PX {
                continue;
            }
            let effective_j_px = assigned[j].unwrap_or_else(|| cluster_j[0] * scale_px_per_unit);
            let gap_px = px - effective_j_px;
            if orig_gap_px.signum() != gap_px.signum() || gap_px.abs() <= 0.1 {
                return false;
            }
        }
        true
    };

    // Resolve same-row collisions one adjacent pair at a time. Resolving
    // one collision can occasionally surface a new one next to it (a moved
    // height can land on a row its *other* neighbour already held), so this
    // keeps re-scanning until a full pass finds nothing left to resolve —
    // bounded at `n` passes, since each pass that makes progress strictly
    // reduces the number of unresolved collisions.
    for _ in 0..n {
        let mut changed = false;
        for k in 1..n {
            let (Some(prev_px), Some(cur_px)) = (assigned[k - 1], assigned[k]) else {
                // Already unsnapped on at least one side: no integer row to
                // collide over any more.
                continue;
            };
            if prev_px != cur_px {
                continue;
            }

            if !pinned(k) && fits(&assigned, k, cur_px + 1.0) {
                assigned[k] = Some(cur_px + 1.0);
                changed = true;
                continue;
            }
            if !pinned(k - 1) && fits(&assigned, k - 1, prev_px - 1.0) {
                assigned[k - 1] = Some(prev_px - 1.0);
                changed = true;
                continue;
            }
            if !pinned(k) {
                assigned[k] = None;
                changed = true;
            }
            if !pinned(k - 1) {
                assigned[k - 1] = None;
                changed = true;
            }
        }
        if !changed {
            break;
        }
    }

    // A glyph with only two distinct touched heights total has no
    // "non-pinned middle" to give ground at all — both are simultaneously
    // the baseline and the cap-height. Neither can fall back to unsnapped
    // (there is no concept of a "detail feature" to merely leave alone
    // here), so if they still collide, force the upper one up by exactly
    // one row instead — the one case where moving a pinned height is the
    // right call.
    if n == 2 {
        if let (Some(lo), Some(hi)) = (assigned[0], assigned[1]) {
            if lo == hi {
                assigned[1] = Some(hi + 1.0);
            }
        }
    }

    // A give-up cluster's raw position is meant to sidestep the collision
    // it gave up resolving — but "raw" is only off-grid by coincidence, and
    // can collide with, or land on the wrong side of, some other cluster
    // entirely (a coordinate that happens to be an exact multiple of the
    // device-pixel grid at this particular size, or simply too close to a
    // cluster its own resolution never considered). Rather than test a
    // couple of fixed candidate positions (this function's own design
    // before a second 2026-12 review — reanchoring next to one neighbour's
    // *resolved* row, trying only that one point, could still miss a
    // perfectly good position in between two neighbours that neither
    // candidate landed on, falling through to the collapse-prone backstop
    // below even though room existed; bundled Lato '*' at 8.125px has
    // exactly such a gap, only ~0.1px wide, between its pinned baseline and
    // its very next cluster), compute the whole range of positions that
    // would `fit` cluster `k` against everyone else's *current* effective
    // position directly: for every other cluster `j` with a genuine
    // (above-`MERGE_DISTANCE_PX`) gap to preserve, `j`'s effective position
    // plus or minus the `fits`-required 0.1px (whichever side `k` must land
    // on) bounds the feasible range from that side; the tightest bound from
    // each side is this cluster's actual feasible interval, not just a
    // couple of points sampled from it.
    // A strict safety margin beyond the 0.1px `fits` itself requires, so a
    // point placed exactly at one of these bounds doesn't sit exactly on a
    // boundary `fits` would reject due to float rounding.
    const MARGIN_PX: f32 = 0.1 + 1e-3;
    let feasible_interval = |assigned: &[Option<f32>], k: usize| -> Option<(f32, f32)> {
        let mut lo = f32::NEG_INFINITY;
        let mut hi = f32::INFINITY;
        for (j, cluster_j) in clusters.iter().enumerate() {
            if j == k {
                continue;
            }
            let orig_gap_px = (clusters[k][0] - cluster_j[0]) * scale_px_per_unit;
            if orig_gap_px.abs() <= MERGE_DISTANCE_PX {
                continue;
            }
            let effective_j_px = assigned[j].unwrap_or_else(|| cluster_j[0] * scale_px_per_unit);
            if orig_gap_px > 0.0 {
                lo = lo.max(effective_j_px + MARGIN_PX);
            } else {
                hi = hi.min(effective_j_px - MARGIN_PX);
            }
        }
        (lo < hi).then_some((lo, hi))
    };

    // Every still-unresolved give-up is revisited: when a feasible
    // interval exists right now, commit the point in it closest to this
    // cluster's own raw position (minimizing distortion from where it
    // would've landed on its own); when none does, whichever neighbour is
    // actually standing in the way gets demoted back to its own give-up
    // state, so either side can find a fit once the conflict is gone. Not
    // guaranteed to fully settle in general — a resolved give-up can be
    // demoted again by a *different* neighbour's own conflict on a later
    // pass, and a pinned cluster is never demoted at all, so a conflict
    // against a pin specifically can persist — but bounded at `n` passes
    // regardless, the same budget every other re-scanning loop in this
    // function uses; the plain-tie backstop right after this loop is what
    // actually guarantees the ordering half of `fits` holds by the time
    // this function returns, even on whatever this loop didn't settle.
    for _ in 0..n {
        let mut changed = false;
        for k in 0..n {
            if assigned[k].is_some() || pinned(k) {
                continue;
            }
            let raw_px = clusters[k][0] * scale_px_per_unit;
            match feasible_interval(&assigned, k) {
                Some((lo, hi)) => {
                    assigned[k] = Some(raw_px.clamp(lo, hi));
                    changed = true;
                }
                None => {
                    for neighbor in [k.checked_sub(1), (k + 1 < n).then_some(k + 1)]
                        .into_iter()
                        .flatten()
                    {
                        if !pinned(neighbor) && assigned[neighbor].is_some() {
                            assigned[neighbor] = None;
                            changed = true;
                        }
                    }
                }
            }
        }
        if !changed {
            break;
        }
    }

    // A give-up can still be individually infeasible even after the loop
    // above — not because the glyph has no room *anywhere*, but because a
    // run of several consecutive give-ups is squeezed between two fixed
    // anchors (a pin, or a cluster the loop above did resolve) that
    // between them hold enough combined room for the whole run, just not
    // for any one of them checked against the others' current positions
    // one at a time (bundled Lato '#' at 8.578125px, x-axis: a pin whose
    // own rounding already undercuts its very next neighbour's raw
    // position crowds out that neighbour and the one before it, even
    // though the pin and the next *resolved* cluster back are themselves
    // far enough apart to fit both). Spread any such maximal run evenly
    // across the room between its bounding anchors when that combined
    // room is enough, trading exact shape for guaranteed separation —
    // consistent with this function's own preference for a controlled
    // compromise over a silent collapse. A run that still doesn't fit
    // even spread evenly is genuinely out of room (a detail-heavy glyph
    // with nowhere left to put a whole chain of features) and falls
    // through to the plain-tie backstop below unchanged.
    let mut run_start = 0;
    while run_start < n {
        if assigned[run_start].is_some() {
            run_start += 1;
            continue;
        }
        let mut run_end = run_start;
        while run_end + 1 < n && assigned[run_end + 1].is_none() {
            run_end += 1;
        }
        // Index 0 and n - 1 are always `Some` (pinned, never cleared), so
        // a maximal run of `None`s can never reach either array edge.
        let anchor_lo =
            assigned[run_start - 1].expect("run is bounded below by a resolved cluster");
        let anchor_hi = assigned[run_end + 1].expect("run is bounded above by a resolved cluster");
        let count = run_end - run_start + 1;
        let gap = (anchor_hi - anchor_lo) / (count + 1) as f32;
        if gap > MARGIN_PX {
            for (offset, k) in (run_start..=run_end).enumerate() {
                assigned[k] = Some(anchor_lo + gap * (offset + 1) as f32);
            }
        }
        run_start = run_end + 1;
    }

    // Final safety net: everything above is best-effort — the bounded
    // re-scans can still leave this glyph's resolution genuinely
    // unsettled (a pin that can never move, with no room left even after
    // run-spreading), and run-spreading itself only checked its own two
    // bounding anchors, not every other cluster `fits` would check
    // against. Validate the whole axis at once, with the identical
    // order-and-separation rule `fits` uses pairwise, before trusting any
    // of it: if every pair with a genuine (above-`MERGE_DISTANCE_PX`) gap
    // still has the right sign and more than 0.1px between them, keep it.
    // If even one pair fails, this glyph's resolution attempt as a whole
    // is unsound — fall back to *every* cluster's own raw, unsnapped
    // position instead of patching the one bad pair (an earlier version
    // of this function tried exactly that, with a plain running-max tie:
    // it silently collapsed a still-valid pair to fix an invalid one, and
    // could move a *pinned* cluster off its own independently-rounded
    // row in the process — the exact bug a third 2026-12 review caught).
    // Raw is always a safe fallback here: distinct cluster anchors are, by
    // construction, always more than `MERGE_DISTANCE_PX` apart in their
    // original positions, and scaling preserves order, so every pair of
    // raw positions already satisfies this same rule on its own — the
    // cost is giving up every integer-row snap this glyph earned at this
    // size, not any further collapse or inversion.
    let mut final_px: Vec<f32> = (0..n)
        .map(|k| assigned[k].unwrap_or_else(|| clusters[k][0] * scale_px_per_unit))
        .collect();
    let axis_is_sound = (0..n).all(|i| {
        ((i + 1)..n).all(|j| {
            let orig_gap_px = (clusters[j][0] - clusters[i][0]) * scale_px_per_unit;
            orig_gap_px <= MERGE_DISTANCE_PX || final_px[j] - final_px[i] > 0.1
        })
    });
    if !axis_is_sound {
        final_px = (0..n).map(|k| clusters[k][0] * scale_px_per_unit).collect();
    }

    let mut snapped = Vec::with_capacity(ys_touched.len());
    for (cluster, &px) in clusters.iter().zip(final_px.iter()) {
        let snapped_y = px / scale_px_per_unit;
        for &original_y in cluster {
            snapped.push(SnappedLevel {
                original_y,
                snapped_y,
            });
        }
    }
    snapped
}

// ---- `Autohint`: blue zones --------------------------------------------
//
// `Normal`/`Full` preserve each *glyph's own* stem widths and keep its own
// baseline/cap-height pinned (see `snap_levels`'s doc), but that pin is
// still computed per glyph, from that glyph's own min/max touched height.
// Real cross-glyph consistency — every capital's cap-height on the exact
// same row, every x-height letter's top on the exact same row, round
// overshoot glyphs (O/C/o/e) rising a small, *consistent* amount above
// their flat counterparts rather than each independently rounding — needs
// font-wide reference heights, not a per-glyph extremum. These are the
// classic FreeType-autofit "blue zones": a handful of alignment heights
// read once from a fixed reference-glyph set, reused for every glyph at
// every size.

/// One font-wide alignment zone: `flat` is the reference height real,
/// non-overshooting glyphs land on (e.g. 'H'/'E'/'T'/'Z'’s cap height);
/// `overshoot` is the reference height a *rounded* glyph in the same
/// family naturally rises past it to (e.g. 'O'/'C'’s cap height) —
/// equal to `flat` when no overshoot reference glyph was available, which
/// `apply_blue_zones` reads as "this family has no overshoot distinct
/// from flat for this zone".
#[derive(Debug, Clone, Copy, PartialEq)]
struct BlueZone {
    flat: f32,
    overshoot: f32,
}

/// This face's alignment zones (#261 follow-up scope item 3), computed once
/// per face by [`compute_blue_zones`] and cached on [`crate::sfnt::SfntFace`]
/// — see that type's own `blue_zones` method. A zone is `None` when none of
/// its reference glyphs resolved in this face's cmap (e.g. a symbol-only
/// font with no Latin letters); `apply_blue_zones` simply skips a `None`
/// zone, so a glyph with nothing to match falls back to exactly `Normal`'s
/// own per-glyph pin.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct BlueZones {
    cap: Option<BlueZone>,
    baseline: Option<BlueZone>,
    xheight: Option<BlueZone>,
}

/// Median of `chars`' resolved glyphs' ink-bounds edge (`top`: `max_y`,
/// else `min_y`) in this face, skipping any character absent from its cmap
/// or whose outline fails to decode. `None` when not a single reference
/// character resolved.
fn reference_edge(face: &crate::sfnt::SfntFace, chars: &[char], top: bool) -> Option<f32> {
    let mut ys: Vec<f32> = chars
        .iter()
        .filter_map(|&ch| {
            let gid = face.glyph_index(ch)?;
            let outline = face.glyph_outline(gid).ok()?;
            if outline.commands.is_empty() {
                return None;
            }
            Some(if top {
                outline.ink_bounds.max_y
            } else {
                outline.ink_bounds.min_y
            })
        })
        .collect();
    if ys.is_empty() {
        return None;
    }
    ys.sort_by(|a, b| {
        a.partial_cmp(b)
            .expect("font-unit coordinates are never NaN")
    });
    Some(ys[ys.len() / 2])
}

/// Compute `face`'s blue zones from a fixed, FreeType-autofit-style
/// reference-glyph set: flat cap-height from `H`/`E`/`T`/`Z`’s tops, cap
/// overshoot from `O`/`C`’s tops; flat baseline from the same `H`/`E`/`T`/`Z`
/// set's bottoms, baseline undershoot from `O`/`C`’s bottoms; flat x-height
/// from `x`/`z`’s tops, x-height overshoot from `o`/`e`’s tops. Each zone's
/// `flat` is `None` (so `apply_blue_zones` skips it) only if every one of
/// its own flat-reference characters is absent from the face; `overshoot`
/// falls back to `flat` (a zero-width zone — no overshoot allowance) when
/// its own overshoot-reference characters are absent instead, rather than
/// guessing a value nothing in the face actually supports.
pub fn compute_blue_zones(face: &crate::sfnt::SfntFace) -> BlueZones {
    let cap = reference_edge(face, &['H', 'E', 'T', 'Z'], true).map(|flat| BlueZone {
        flat,
        overshoot: reference_edge(face, &['O', 'C'], true).unwrap_or(flat),
    });
    let baseline = reference_edge(face, &['H', 'E', 'T', 'Z'], false).map(|flat| BlueZone {
        flat,
        overshoot: reference_edge(face, &['O', 'C'], false).unwrap_or(flat),
    });
    let xheight = reference_edge(face, &['x', 'z'], true).map(|flat| BlueZone {
        flat,
        overshoot: reference_edge(face, &['o', 'e'], true).unwrap_or(flat),
    });
    BlueZones {
        cap,
        baseline,
        xheight,
    }
}

/// Within this fraction of the font's own em square, an edge is considered
/// a match for a blue zone's `flat`/`overshoot` reference — loose enough to
/// absorb the handful of font-unit noise real glyph design leaves between,
/// say, 'B'’s own cap height and 'H'’s, tight enough that an unrelated
/// feature (a superscript figure, a diacritic) never falsely matches.
const BLUE_ZONE_MATCH_EM_FRACTION: f32 = 0.02;

/// Refine `levels` (already fully resolved by [`snap_stems_and_edges`]) by
/// re-anchoring every edge that matches one of `zones`'s reference heights
/// onto that zone's own font-wide row, instead of the per-glyph row the
/// baseline/stem passes resolved it to independently. Only
/// [`HintingMode::Autohint`] calls this — see [`hint_outline`].
///
/// An edge matches a zone when its ink side is the side that zone implies
/// (a top zone — cap or x-height — only ever matches a `Below`-ink edge,
/// since cap-height/x-height is always a ceiling over a feature; the
/// baseline zone only ever matches an `Above`-ink edge, a floor) and its
/// original height is within [`BLUE_ZONE_MATCH_EM_FRACTION`] of that zone's
/// `flat` or `overshoot` reference, whichever is closer. The matched row is
/// `flat` rounded to its own device-pixel row, or — for an edge closer to
/// `overshoot` than to `flat`, when the family's own `overshoot` differs
/// from `flat` at all — that same row offset by `flat`-to-`overshoot`'s own
/// rounded pixel distance, deliberately with no forced minimum: classic
/// hinting's own "overshoot suppression" is exactly this plain rounding, so
/// a true overshoot too small to round to a whole device pixel at this
/// size collapses onto the flat row rather than being shown exaggerated.
///
/// A matched edge that is one side of a [`Stem`] (the same pairing
/// [`snap_stems_and_edges`] already computed) moves together with its own
/// partner, holding the stem's true width (`max(1, round(width_px))`,
/// exactly `snap_stems_and_edges`'s own formula) rather than moving only
/// the matched edge in isolation — a round glyph's outer stroke is
/// routinely paired with its own inner-counter edge a handful of pixels
/// away, and moving just the outer edge to a zone's row would otherwise
/// collide with wherever that inner edge already landed, which the
/// validator below would then have no choice but to reject.
///
/// Every reassignment (the matched edge alone, or the matched edge plus
/// its stem partner together) is proposed on a scratch copy and kept only
/// if [`proposal_keeps_invariants`] accepts it — the same transactional
/// contract [`snap_stems_and_edges`]'s own stem refinement uses, so a zone
/// match can only ever improve on `Normal`'s own resolution, never
/// introduce a fresh collapse or inversion.
fn apply_blue_zones(
    edges: &[GlyphEdge],
    mut levels: Vec<SnappedLevel>,
    scale_px_per_unit: f32,
    units_per_em: f32,
    zones: &BlueZones,
) -> Vec<SnappedLevel> {
    let tolerance = units_per_em * BLUE_ZONE_MATCH_EM_FRACTION;
    let top_zones = [zones.cap, zones.xheight];
    // A matched edge that is one side of a `Stem` (see `pair_stems`) moves
    // together with its own partner, preserving the stem's true width —
    // moving only the matched edge in isolation routinely collides with
    // whatever row its own partner (a real, nearby feature, not an
    // unrelated occupant) already resolved to, which the validator then
    // has no choice but to reject.
    let (stems, _unpaired) = pair_stems(edges, units_per_em);

    for edge in edges {
        let Some(level_idx) = levels
            .iter()
            .position(|l| (l.original_y - edge.y).abs() < COINCIDENT_EPSILON)
        else {
            continue;
        };

        let candidate_zones: &[Option<BlueZone>] = match edge.side {
            Some(InkSide::Below) => &top_zones,
            Some(InkSide::Above) => std::slice::from_ref(&zones.baseline),
            None => &[],
        };
        let Some(zone) = candidate_zones.iter().copied().flatten().find(|zone| {
            (edge.y - zone.flat)
                .abs()
                .min((edge.y - zone.overshoot).abs())
                <= tolerance
        }) else {
            continue;
        };

        let dist_to_flat = (edge.y - zone.flat).abs();
        let dist_to_overshoot = (edge.y - zone.overshoot).abs();
        let is_overshoot = zone.overshoot != zone.flat && dist_to_overshoot < dist_to_flat;

        // Plain rounding, deliberately with no forced minimum: a true
        // overshoot that rounds to 0 device pixels at this size — the
        // common case at small sizes, classic hinting's own "overshoot
        // suppression" — lands on exactly the flat row instead of an
        // exaggerated one; only a true overshoot that actually rounds to a
        // whole pixel or more is ever shown as a distinct row.
        let flat_row_px = (zone.flat * scale_px_per_unit).round();
        let target_px = if is_overshoot {
            let delta_px = (zone.overshoot - zone.flat) * scale_px_per_unit;
            flat_row_px + delta_px.round()
        } else {
            flat_row_px
        };

        let mut trial = levels.clone();
        let mut moved = vec![level_idx];
        trial[level_idx].snapped_y = target_px / scale_px_per_unit;

        if let Some(stem) = stems.iter().find(|s| {
            (s.top_y - edge.y).abs() < COINCIDENT_EPSILON
                || (s.bottom_y - edge.y).abs() < COINCIDENT_EPSILON
        }) {
            let is_bottom = (stem.bottom_y - edge.y).abs() < COINCIDENT_EPSILON;
            let partner_y = if is_bottom { stem.top_y } else { stem.bottom_y };
            if let Some(partner_idx) = levels
                .iter()
                .position(|l| (l.original_y - partner_y).abs() < COINCIDENT_EPSILON)
            {
                let true_width_px = (stem.top_y - stem.bottom_y) * scale_px_per_unit;
                let snapped_width_px = true_width_px.round().max(1.0);
                let partner_target_px = if is_bottom {
                    target_px + snapped_width_px
                } else {
                    target_px - snapped_width_px
                };
                trial[partner_idx].snapped_y = partner_target_px / scale_px_per_unit;
                moved.push(partner_idx);
            }
        }

        if proposal_keeps_invariants(&levels, &trial, scale_px_per_unit, &moved) {
            levels = trial;
        }
    }
    levels
}

/// Fill in the untouched run `[gap_start, end)` (cyclic, may wrap past the
/// end of the slice) between touched anchors `a` and `end`, given each
/// anchor's original/hinted y.
fn interpolate_gap(
    ys: &[f32],
    hinted: &mut [f32],
    a: usize,
    gap_start: usize,
    end: usize,
    gap_start_is_touched: bool,
) {
    if gap_start_is_touched {
        // `gap_start == end`: the run from `a` wrapped straight back onto a
        // touched point with no untouched point in between.
        return;
    }
    let n = ys.len();
    let orig_a = ys[a];
    let orig_b = ys[end];
    let new_a = hinted[a];
    let new_b = hinted[end];
    let denom = orig_b - orig_a;

    let mut g = gap_start;
    loop {
        let orig_g = ys[g];
        hinted[g] = if denom.abs() > f32::EPSILON {
            let t = (orig_g - orig_a) / denom;
            if (0.0..=1.0).contains(&t) {
                new_a + t * (new_b - new_a)
            } else {
                let delta_a = new_a - orig_a;
                let delta_b = new_b - orig_b;
                if (orig_g - orig_a).abs() <= (orig_g - orig_b).abs() {
                    orig_g + delta_a
                } else {
                    orig_g + delta_b
                }
            }
        } else {
            // `a` and `end` coincide in y (a flat span straddling the
            // wrap): both anchors shift by the same delta, so every
            // untouched point in between follows that same shift.
            orig_g + (new_a - orig_a)
        };
        if g == end {
            break;
        }
        g = (g + 1) % n;
        if g == end {
            // `end` itself is touched and already hinted; stop before
            // overwriting it.
            break;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::outline::OutlineBounds;

    /// A single-contour outline shaped like a flat-topped, flat-bottomed
    /// stem (an 'H'-crossbar-ish rectangle) whose horizontal edges sit at a
    /// non-grid-aligned height for the chosen test scale, with one
    /// off-curve control point thrown into a side edge so the control-point
    /// bookkeeping is exercised too.
    fn stem_outline() -> GlyphOutline {
        GlyphOutline {
            units_per_em: 1000,
            ink_bounds: OutlineBounds {
                min_x: 0.0,
                min_y: 0.0,
                // Control-point-inclusive, matching `sfnt::bounds_of`'s
                // convention: the bowed right edge's control point (`cx:
                // 105.0` below) extends past the 100.0 on-curve edge.
                max_x: 105.0,
                max_y: 137.0,
            },
            commands: vec![
                OutlineCommand::MoveTo { x: 0.0, y: 0.0 },
                OutlineCommand::LineTo { x: 100.0, y: 0.0 },
                // A slightly bowed right edge via one off-curve control
                // point, rather than a straight line, so the control
                // point's own y gets exercised by the interpolation pass.
                OutlineCommand::QuadTo {
                    cx: 105.0,
                    cy: 68.5,
                    x: 100.0,
                    y: 137.0,
                },
                OutlineCommand::LineTo { x: 0.0, y: 137.0 },
                OutlineCommand::Close,
            ],
        }
    }

    // 13px at 1000 units-per-em: scale = 0.013, chosen so 0.0 and 137.0 are
    // not already integral in pixel space (137.0 * 0.013 = 1.781).
    const SCALE: f32 = 13.0 / 1000.0;

    #[test]
    fn none_mode_is_byte_for_byte_passthrough() {
        let outline = stem_outline();
        let hinted = hint_outline(&outline, SCALE, HintingMode::None);
        assert_eq!(hinted, outline);
    }

    #[test]
    fn non_positive_scale_is_also_a_passthrough() {
        let outline = stem_outline();
        assert_eq!(hint_outline(&outline, 0.0, HintingMode::Light), outline);
        assert_eq!(hint_outline(&outline, -1.0, HintingMode::Light), outline);
    }

    #[test]
    fn light_mode_snaps_extrema_to_the_pixel_grid() {
        let outline = stem_outline();
        let hinted = hint_outline(&outline, SCALE, HintingMode::Light);
        assert_ne!(
            hinted, outline,
            "hinting must measurably change the outline"
        );

        let OutlineCommand::MoveTo { y: bottom, .. } = hinted.commands[0] else {
            panic!("expected MoveTo");
        };
        let OutlineCommand::LineTo { y: top, .. } = hinted.commands[3] else {
            panic!("expected LineTo");
        };
        // Both touched extrema (the flat bottom and flat top edges) land
        // exactly on a device pixel row post-hint.
        assert_pixel_aligned(bottom, SCALE);
        assert_pixel_aligned(top, SCALE);
        // The top edge (137.0) did not already land on a pixel row at this
        // scale — that's why hinting had something to do. (The bottom edge,
        // 0.0, is trivially aligned at every scale, so it isn't a useful
        // "before" check.)
        assert!(!is_pixel_aligned(137.0, SCALE));
        assert_ne!(top, 137.0);
    }

    #[test]
    fn light_mode_interpolates_the_control_point_between_touched_anchors() {
        let outline = stem_outline();
        let hinted = hint_outline(&outline, SCALE, HintingMode::Light);

        let OutlineCommand::QuadTo { cy, .. } = hinted.commands[2] else {
            panic!("expected QuadTo");
        };
        // The control point sat exactly halfway between the two touched
        // edges (0.0 and 137.0); it must still sit halfway between their
        // *hinted* heights, not have snapped to a grid line of its own.
        let OutlineCommand::MoveTo { y: bottom, .. } = hinted.commands[0] else {
            panic!()
        };
        let OutlineCommand::LineTo { y: top, .. } = hinted.commands[3] else {
            panic!()
        };
        let expected_midpoint = (bottom + top) / 2.0;
        assert!((cy - expected_midpoint).abs() < 1e-4);
    }

    #[test]
    fn hinting_is_idempotent() {
        let outline = stem_outline();
        let once = hint_outline(&outline, SCALE, HintingMode::Light);
        let twice = hint_outline(&once, SCALE, HintingMode::Light);
        assert_eq!(once, twice);
    }

    #[test]
    fn ink_bounds_track_the_hinted_points() {
        let outline = stem_outline();
        let hinted = hint_outline(&outline, SCALE, HintingMode::Light);
        assert_ne!(hinted.ink_bounds, outline.ink_bounds);
        assert_eq!(hinted.ink_bounds.min_x, outline.ink_bounds.min_x);
        assert_eq!(hinted.ink_bounds.max_x, outline.ink_bounds.max_x);
    }

    #[test]
    fn empty_contour_data_does_not_panic() {
        let outline = GlyphOutline {
            units_per_em: 1000,
            ink_bounds: OutlineBounds::default(),
            commands: vec![
                OutlineCommand::MoveTo { x: 0.0, y: 0.0 },
                OutlineCommand::Close,
            ],
        };
        let hinted = hint_outline(&outline, SCALE, HintingMode::Light);
        assert_eq!(hinted.commands.len(), outline.commands.len());
    }

    #[test]
    fn multi_contour_glyph_hints_against_one_shared_level_table() {
        // Two disjoint stems (e.g. the two strokes of an 'll') at different,
        // both non-grid-aligned heights, far enough apart that snapping
        // must still land every touched edge on a pixel row.
        let outline = GlyphOutline {
            units_per_em: 1000,
            ink_bounds: OutlineBounds {
                min_x: 0.0,
                min_y: 0.0,
                max_x: 200.0,
                max_y: 140.0,
            },
            commands: vec![
                OutlineCommand::MoveTo { x: 0.0, y: 3.0 },
                OutlineCommand::LineTo { x: 20.0, y: 3.0 },
                OutlineCommand::LineTo { x: 20.0, y: 133.0 },
                OutlineCommand::LineTo { x: 0.0, y: 133.0 },
                OutlineCommand::Close,
                OutlineCommand::MoveTo { x: 100.0, y: 7.0 },
                OutlineCommand::LineTo { x: 120.0, y: 7.0 },
                OutlineCommand::LineTo { x: 120.0, y: 140.0 },
                OutlineCommand::LineTo { x: 100.0, y: 140.0 },
                OutlineCommand::Close,
            ],
        };
        let hinted = hint_outline(&outline, SCALE, HintingMode::Light);

        let ys_of = |cmds: &[OutlineCommand], range: std::ops::Range<usize>| -> Vec<f32> {
            range
                .map(|i| match cmds[i] {
                    OutlineCommand::MoveTo { y, .. } | OutlineCommand::LineTo { y, .. } => y,
                    _ => panic!("expected a coordinate-bearing command"),
                })
                .collect()
        };
        for y in ys_of(&hinted.commands, 0..4) {
            assert_pixel_aligned(y, SCALE);
        }
        for y in ys_of(&hinted.commands, 5..9) {
            assert_pixel_aligned(y, SCALE);
        }
    }

    #[test]
    fn a_thin_feature_split_across_two_contours_never_collapses() {
        // Mirrors an 'e'/'o'/'c': the feature's top edge lives on one
        // contour (e.g. an inner "eye") and its bottom edge on a different,
        // disjoint contour (the outer bowl) — only 123 units (≈0.54px at
        // 9px, the same gap `staircase_with_thin_crossbar` uses) apart. A
        // per-contour level table can't see this coupling at all; only a
        // glyph-wide one can keep the two edges from rounding onto the same
        // row (see the module's own regression history for why this matters
        // — this exact split was found broken against the real Abel face).
        let outline = GlyphOutline {
            units_per_em: 2048,
            ink_bounds: OutlineBounds {
                min_x: 0.0,
                min_y: 0.0,
                max_x: 200.0,
                max_y: 1434.0,
            },
            commands: vec![
                // Outer contour: bottom edge at y = 778.0.
                OutlineCommand::MoveTo { x: 0.0, y: 0.0 },
                OutlineCommand::LineTo { x: 200.0, y: 0.0 },
                OutlineCommand::LineTo { x: 200.0, y: 778.0 },
                OutlineCommand::LineTo { x: 0.0, y: 778.0 },
                OutlineCommand::Close,
                // Inner contour: top edge at y = 655.0, only 123 units
                // below the outer contour's own bottom edge above.
                OutlineCommand::MoveTo { x: 50.0, y: 300.0 },
                OutlineCommand::LineTo { x: 150.0, y: 300.0 },
                OutlineCommand::LineTo { x: 150.0, y: 655.0 },
                OutlineCommand::LineTo { x: 50.0, y: 655.0 },
                OutlineCommand::Close,
            ],
        };
        for size_px in [8.0, 9.0, 11.0, 16.0, 24.0, 40.0] {
            let scale = size_px / outline.units_per_em as f32;
            let hinted = hint_outline(&outline, scale, HintingMode::Light);
            let outer_bottom = command_y(&hinted, 2);
            let inner_top = command_y(&hinted, 7);
            assert!(
                outer_bottom > inner_top,
                "size {size_px}px: the two edges (123 units apart) collapsed \
                 onto the same row across contours: outer_bottom={outer_bottom}, \
                 inner_top={inner_top}"
            );
        }
    }

    /// An 8-point single-contour "staircase" outline shaped like a glyph's
    /// left stem with a thin crossbar notch cut into it (mirrors the real
    /// Abel-Regular 'H' profile this regression was found against — see
    /// the module docs): four touched levels at `y = 0, 655, 778, 1434` in
    /// a 2048-unit em, the middle two only 123 units (≈0.54px at 9px) apart.
    fn staircase_with_thin_crossbar() -> GlyphOutline {
        let pts = [
            (0.0, 0.0),
            (100.0, 0.0),
            (100.0, 655.0),
            (200.0, 655.0),
            (200.0, 778.0),
            (100.0, 778.0),
            (100.0, 1434.0),
            (0.0, 1434.0),
        ];
        let mut commands = vec![OutlineCommand::MoveTo {
            x: pts[0].0,
            y: pts[0].1,
        }];
        for &(x, y) in &pts[1..] {
            commands.push(OutlineCommand::LineTo { x, y });
        }
        commands.push(OutlineCommand::Close);
        GlyphOutline {
            units_per_em: 2048,
            ink_bounds: bounds_of(&commands),
            commands,
        }
    }

    #[test]
    fn thin_crossbar_never_collapses_to_zero_height_across_sizes() {
        let outline = staircase_with_thin_crossbar();
        let upem = outline.units_per_em as f32;
        for size_px in 8..=40 {
            let scale = size_px as f32 / upem;
            let hinted = hint_outline(&outline, scale, HintingMode::Light);
            let crossbar_bottom = command_y(&hinted, 2);
            let crossbar_top = command_y(&hinted, 4);
            assert!(
                crossbar_top > crossbar_bottom,
                "size {size_px}px: crossbar collapsed ({crossbar_bottom} >= {crossbar_top})"
            );
            // Every one of the 4 distinct original heights must still be
            // distinct post-hint — the minimum-separation rule must not
            // merge a different, unrelated pair either.
            let ys: Vec<f32> = (0..8).map(|i| command_y(&hinted, i)).collect();
            let mut distinct = ys.clone();
            distinct.sort_by(|a, b| a.partial_cmp(b).unwrap());
            distinct.dedup_by(|a, b| (*a - *b).abs() < 1e-6);
            assert_eq!(
                distinct.len(),
                4,
                "size {size_px}px: expected 4 distinct heights, got {distinct:?}"
            );
        }
    }

    fn command_y(outline: &GlyphOutline, index: usize) -> f32 {
        match outline.commands[index] {
            OutlineCommand::MoveTo { y, .. } | OutlineCommand::LineTo { y, .. } => y,
            ref other => panic!("expected a coordinate-bearing command, got {other:?}"),
        }
    }

    /// White-box coverage of [`snap_levels`] itself, directly: a battery of
    /// (gap, scale) pairs spanning "far apart" (never affected), "would
    /// collide but too far apart to merge" (must separate by 1px), "close
    /// enough to merge" (must land on one shared row, not be forced apart),
    /// and "coincident" (must stay equal) — the four regimes
    /// [`thin_crossbar_never_collapses_to_zero_height_across_sizes`] and
    /// [`a_thin_feature_split_across_two_contours_never_collapses`] above
    /// only sample indirectly through real glyph-shaped geometry.
    #[test]
    fn snap_levels_preserves_min_separation_merges_overshoots_and_coincidence() {
        for scale in [0.004, 0.0095, 0.013, 0.02, 0.05] {
            // Two levels far enough apart that independent rounding can
            // never collide them (>= 1 device pixel): untouched by the
            // minimum-separation rule.
            let far = snap_levels(&[0.0, 2.0 / scale], scale);
            assert_eq!(far[0].snapped_y, 0.0);
            assert!((far[1].snapped_y - (2.0 / scale * scale).round() / scale).abs() < 1e-6);

            // Two levels farther apart than `MERGE_DISTANCE_PX` (so they
            // are not merged) but still close enough that independent
            // rounding can collide them: must end up at least one device
            // pixel apart, in original order.
            let near = snap_levels(&[0.0, 0.6 / scale], scale);
            let gap_px = (near[1].snapped_y - near[0].snapped_y) * scale;
            assert!(
                gap_px >= 1.0 - 1e-4,
                "scale {scale}: gap {gap_px}px collapsed"
            );

            // Two levels closer than `MERGE_DISTANCE_PX` apart — an
            // overshoot, not a real second feature — must land on the
            // *same* row rather than being forced apart: collapsing the
            // overshoot onto its base zone is what makes hinting crisper.
            let overshoot = snap_levels(&[0.0, 0.15 / scale], scale);
            assert_eq!(
                overshoot[0].snapped_y, overshoot[1].snapped_y,
                "scale {scale}: an overshoot within MERGE_DISTANCE_PX must merge, not separate"
            );

            // Genuinely coincident levels (within COINCIDENT_EPSILON) must
            // not be forced apart — they are the same feature.
            let coincident = snap_levels(&[1.0, 1.0], scale);
            assert_eq!(coincident.len(), 1, "exact duplicates dedupe to one level");
        }
    }

    fn is_pixel_aligned(y: f32, scale: f32) -> bool {
        let px = y * scale;
        (px - px.round()).abs() < 1e-4
    }

    fn assert_pixel_aligned(y: f32, scale: f32) {
        assert!(
            is_pixel_aligned(y, scale),
            "{y} is not pixel-aligned at scale {scale} ({} px)",
            y * scale
        );
    }
}
