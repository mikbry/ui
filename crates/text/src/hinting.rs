//! From-scratch y-axis grid-fitting for resolved glyph outlines (#261).
//!
//! Real font hinting ("grid-fitting") snaps outline-defining points onto
//! pixel boundaries at a target size, so a stem or crossbar that would
//! otherwise straddle two pixel rows lands cleanly on one — the structural
//! reason hinted text looks crisper than an unhinted outline at the same
//! pixel density, independent of anti-aliasing quality.
//!
//! This module implements a simplified, single-axis (y-only) variant of
//! TrueType's classic two-pass algorithm: touch every **on-curve** point
//! that is a local y extremum relative to its nearest on-curve neighbours
//! (off-curve [`OutlineCommand::QuadTo`] control points are never touch
//! candidates — they aren't rasterized points themselves, only the curve
//! they help define is, and touching one directly can warp a small round
//! feature like a dotted 'i'’s dot into a visibly broken shape), snap those
//! touched heights to the pixel grid **glyph-wide** (see [`snap_levels`]
//! for why per-contour snapping is wrong), then interpolate every other
//! point's y proportionally between its two nearest touched neighbours —
//! the same "interpolate untouched points" (IUP) rule TrueType bytecode
//! hints apply, without the bytecode VM or any stem/zone metadata a real
//! hinter would also consult. `x` is left untouched: advances, kerning, and
//! layout never see a different result under hinting, only the rasterized
//! shape does.
//!
//! A single glyph outline is frequently built from *several* contours whose
//! features are coupled — an 'e'’s crossbar has its top edge on the inner
//! (eye) contour and its bottom edge on the outer contour; 'o'/'c' split
//! their stroke the same way; an 'i' splits its stem and dot across two
//! disjoint contours entirely. Snapping each contour's touched heights in
//! isolation can't see that coupling, so two edges a fixed, often
//! sub-pixel, distance apart can independently round onto the very same
//! row and erase the whole feature — a regression, not a crisper glyph.
//! [`snap_levels`] builds one glyph-wide, ascending table of distinct
//! touched heights (gathered from *every* contour before any rounding
//! happens) and enforces a minimum 1-device-pixel gap between any two
//! levels that were genuinely distinct — merging levels close enough in
//! font-space to be the same feature (an overshoot a fraction of a pixel
//! off some other zone) onto one shared row instead, so collapsing an
//! overshoot stays "crisper", and separating a real stroke stays intact.
//!
//! Per the workspace's "own the stack" commitment ([`crate`] module docs),
//! this is written from scratch — no external hinting/shaping crate.

use crate::outline::{GlyphOutline, OutlineCommand};
use crate::sfnt::bounds_of;
use crate::system::HintingMode;

/// Grid-fit `outline`'s y-coordinates for rendering at `scale_px_per_unit`
/// (device pixels per font design unit — e.g. `font_size_px / units_per_em`)
/// under `mode`.
///
/// [`HintingMode::None`] is a true pass-through: an identical clone of
/// `outline`, no grid-fitting applied. Every other variant currently routes
/// through the same y-axis autohinter described in the module docs — the
/// enum's finer distinctions (stem-only `Light` vs. full `Full`, bytecode
/// `Autohint`) are not yet implemented; see #624 for the x-axis/stem-width
/// work this leaves on the table. A non-positive
/// `scale_px_per_unit` (never produced by a real layout, but not a type
/// error either) also passes the outline through unchanged rather than
/// dividing by zero.
pub fn hint_outline(
    outline: &GlyphOutline,
    scale_px_per_unit: f32,
    mode: HintingMode,
) -> GlyphOutline {
    // `scale_px_per_unit > 0.0` is false for NaN too, so the `!` below
    // passes a non-finite scale through unhinted rather than dividing by
    // zero or propagating NaN into every coordinate.
    let scale_is_positive = scale_px_per_unit > 0.0;
    if mode == HintingMode::None || !scale_is_positive {
        return outline.clone();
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
    let touched_ys: Vec<f32> = contours
        .iter()
        .flat_map(|c| {
            c.ys.iter()
                .zip(c.touched.iter())
                .filter(|&(_, &t)| t)
                .map(|(&y, _)| y)
        })
        .collect();
    let levels = snap_levels(&touched_ys, scale_px_per_unit);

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
    ys: Vec<f32>,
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
        let mut ys = Vec::new();
        let mut on_curve = Vec::new();
        for (offset, cmd) in commands.iter().enumerate() {
            let command_index = base_index + offset;
            match *cmd {
                OutlineCommand::MoveTo { y, .. } | OutlineCommand::LineTo { y, .. } => {
                    slots.push(PointSlot {
                        command_index,
                        is_control: false,
                    });
                    ys.push(y);
                    on_curve.push(true);
                }
                OutlineCommand::QuadTo { cy, y, .. } => {
                    slots.push(PointSlot {
                        command_index,
                        is_control: true,
                    });
                    ys.push(cy);
                    on_curve.push(false);
                    slots.push(PointSlot {
                        command_index,
                        is_control: false,
                    });
                    ys.push(y);
                    on_curve.push(true);
                }
                // `Close` carries no coordinates.
                OutlineCommand::Close => {}
            }
        }

        let touched = touched_on_curve(&ys, &on_curve);
        Self { slots, ys, touched }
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
fn touched_on_curve(ys: &[f32], on_curve: &[bool]) -> Vec<bool> {
    let n = ys.len();
    let mut touched = vec![false; n];
    let on_curve_indices: Vec<usize> = (0..n).filter(|&i| on_curve[i]).collect();
    let m = on_curve_indices.len();
    if m == 0 {
        // Degenerate (shouldn't occur for a well-formed decoded outline —
        // `SfntFace::glyph_outline`'s `emit_contour` always synthesizes a
        // real on-curve point at an implied off-curve/off-curve midpoint),
        // but touching every point unconditionally is still a safe
        // fallback: no panic, hinting just can't do better than a no-op
        // here since there is no real anchor to interpolate between.
        return vec![true; n];
    }
    if m == 1 {
        touched[on_curve_indices[0]] = true;
        return touched;
    }
    for (k, &idx) in on_curve_indices.iter().enumerate() {
        let prev = ys[on_curve_indices[(k + m - 1) % m]];
        let next = ys[on_curve_indices[(k + 1) % m]];
        let y = ys[idx];
        touched[idx] = (y >= prev && y >= next) || (y <= prev && y <= next);
    }
    touched
}

/// Two original y values within this many font units of each other are
/// treated as the same touched level (a flat edge's corner points, or
/// floating-point noise from the decoder) rather than two distinct, close
/// features. Font-unit, not pixel, scale: at any usual `units_per_em` this
/// is far below one device pixel even at the largest realistic text size.
const COINCIDENT_EPSILON: f32 = 1e-3;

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
///   rounded row too. Two adjacent heights that land on the very same row
///   get resolved **locally**: move whichever side of the pair isn't
///   pinned one row away from the collision, but only if that row isn't
///   already *another* height's own effective row (checked against that
///   side's own next-but-one neighbour, using its resolved row if it has
///   one or its own raw position if it doesn't — comparing against a
///   gave-up neighbour's resolved slot, which no longer exists, would let
///   this move sail straight past it and invert the two) — otherwise the
///   move would just relocate the collision instead of resolving it. If
///   neither direction has a free row, this function gives up on
///   separating this one pair: the non-pinned side(s) fall back to their
///   own original, unsnapped position instead of forcing a row that isn't
///   actually available — never ripples into pushing every other level in
///   the glyph off its own independently-correct position, unlike forcing
///   it onto *some* row would. This only ever triggers for a detail-heavy
///   glyph with a long run of touched heights each closer together than
///   one device pixel (common at very small sizes — e.g. Abel-Regular's
///   'B' at 8px has 9 touched levels inside a ~5.6px total span, too many
///   to each get a full pixel row without inflating the glyph's rendered
///   height well past 'H'’s own, pinned-consistent height). One known
///   imprecision this leaves: when the non-pinned side of a give-up pair
///   sits next to a *pinned* height instead of another non-pinned one, the
///   pinned side has already moved by its own independent rounding but the
///   give-up side hasn't moved at all — so the pair's rendered gap can
///   differ from its original, pre-hint gap by up to the pinned side's own
///   rounding error (at most half a device pixel), thinning or thickening
///   that one feature slightly rather than reproducing it exactly. Real
///   stem-width preservation (pairing edges into stems and snapping the
///   *pair* as a unit) is the proper fix and is left to #624, alongside
///   `Normal`/`Full`/`Autohint`'s own not-yet-implemented x-axis work.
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

            // A neighbour's *effective* row: its resolved integer row if it
            // has one, or its own raw (unsnapped) position converted to
            // device pixels otherwise. Using `assigned[i]` directly here
            // would let a move sail straight past an already-gave-up
            // (`None`) neighbour — `None` means "not on an integer row",
            // not "not there" — and invert that neighbour's own stroke.
            let effective_px =
                |i: usize| assigned[i].unwrap_or_else(|| clusters[i][0] * scale_px_per_unit);
            let next_blocks = |candidate: f32| (k + 1 < n) && effective_px(k + 1) <= candidate;
            let prev_blocks = |candidate: f32| (k >= 2) && effective_px(k - 2) >= candidate;

            if !pinned(k) && !next_blocks(cur_px + 1.0) {
                assigned[k] = Some(cur_px + 1.0);
                changed = true;
                continue;
            }
            if !pinned(k - 1) && !prev_blocks(prev_px - 1.0) {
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

    let mut snapped = Vec::with_capacity(ys_touched.len());
    for (cluster, &maybe_px) in clusters.iter().zip(assigned.iter()) {
        let snapped_y = match maybe_px {
            Some(px) => px / scale_px_per_unit,
            None => cluster[0],
        };
        for &original_y in cluster {
            snapped.push(SnappedLevel {
                original_y,
                snapped_y,
            });
        }
    }
    snapped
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
