//! From-scratch y-axis grid-fitting for resolved glyph outlines (#261).
//!
//! Real font hinting ("grid-fitting") snaps outline-defining points onto
//! pixel boundaries at a target size, so a stem or crossbar that would
//! otherwise straddle two pixel rows lands cleanly on one — the structural
//! reason hinted text looks crisper than an unhinted outline at the same
//! pixel density, independent of anti-aliasing quality.
//!
//! This module implements a simplified, single-axis (y-only) variant of
//! TrueType's classic two-pass algorithm: touch each contour's local y
//! extrema (and any point already coincident with a touched neighbour),
//! snap those to the pixel grid, then interpolate every other point's y
//! proportionally between its two nearest touched neighbours — the same
//! "interpolate untouched points" (IUP) rule TrueType bytecode hints apply,
//! without the bytecode VM or any stem/zone metadata a real hinter would
//! also consult. `x` is left untouched: advances, kerning, and layout never
//! see a different result under hinting, only the rasterized shape does.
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
/// `Autohint`) are not yet implemented; see #261's follow-up tracker for the
/// x-axis/stem-width work this leaves on the table. A non-positive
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
    let mut start = 0usize;
    while start < commands.len() {
        let mut end = start + 1;
        while end < commands.len() && !matches!(commands[end], OutlineCommand::MoveTo { .. }) {
            end += 1;
        }
        hint_contour(&mut commands[start..end], scale_px_per_unit);
        start = end;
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

/// Grid-fit one contour (a `MoveTo ..= Close`-bounded slice) in place.
fn hint_contour(commands: &mut [OutlineCommand], scale_px_per_unit: f32) {
    let mut slots: Vec<PointSlot> = Vec::new();
    let mut ys: Vec<f32> = Vec::new();
    for (command_index, cmd) in commands.iter().enumerate() {
        match *cmd {
            OutlineCommand::MoveTo { y, .. } | OutlineCommand::LineTo { y, .. } => {
                slots.push(PointSlot {
                    command_index,
                    is_control: false,
                });
                ys.push(y);
            }
            OutlineCommand::QuadTo { cy, y, .. } => {
                slots.push(PointSlot {
                    command_index,
                    is_control: true,
                });
                ys.push(cy);
                slots.push(PointSlot {
                    command_index,
                    is_control: false,
                });
                ys.push(y);
            }
            // `Close` carries no coordinates.
            OutlineCommand::Close => {}
        }
    }
    if ys.is_empty() {
        return;
    }

    let hinted_ys = hint_contour_y(&ys, scale_px_per_unit);
    for (slot, new_y) in slots.into_iter().zip(hinted_ys) {
        match (&mut commands[slot.command_index], slot.is_control) {
            (OutlineCommand::MoveTo { y, .. }, false) => *y = new_y,
            (OutlineCommand::LineTo { y, .. }, false) => *y = new_y,
            (OutlineCommand::QuadTo { y, .. }, false) => *y = new_y,
            (OutlineCommand::QuadTo { cy, .. }, true) => *cy = new_y,
            // `slots` is built from the same match above, over the same
            // `commands` slice, with no mutation in between — every entry
            // names a command/field pair that still holds a y-coordinate.
            _ => unreachable!("point slot no longer names a coordinate field"),
        }
    }
}

/// Simplified y-only IUP grid-fit over one contour's cyclic point sequence,
/// in traversal order.
///
/// A point is "touched" when it is a local extremum relative to its
/// immediate cyclic neighbours (`>=` / `<=` both, so a flat run of points at
/// the same extreme height are all touched together, not just one). Touched
/// points snap to the nearest device pixel; every point between two touched
/// points is interpolated proportionally to where its original y fell
/// between those neighbours' original ys, the same rule TrueType's `IUP[]`
/// instruction applies. A point outside that original range ("overshoot",
/// possible when a contour is not y-monotonic between two touched points)
/// shifts by its nearer touched neighbour's own delta instead of
/// extrapolating past it.
fn hint_contour_y(ys: &[f32], scale_px_per_unit: f32) -> Vec<f32> {
    let n = ys.len();
    let mut touched = vec![false; n];
    if n == 1 {
        touched[0] = true;
    } else {
        for i in 0..n {
            let prev = ys[(i + n - 1) % n];
            let next = ys[(i + 1) % n];
            let y = ys[i];
            touched[i] = (y >= prev && y >= next) || (y <= prev && y <= next);
        }
    }

    let mut hinted = ys.to_vec();
    for i in 0..n {
        if touched[i] {
            hinted[i] = (ys[i] * scale_px_per_unit).round() / scale_px_per_unit;
        }
    }
    if touched.iter().all(|&t| t) {
        return hinted;
    }

    let first_touched = touched
        .iter()
        .position(|&t| t)
        .expect("not every point is touched (checked above), so at least one touched point exists");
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
    fn multi_contour_glyph_hints_each_contour_independently() {
        // Two disjoint stems (e.g. the two strokes of an 'll') at different,
        // both non-grid-aligned heights.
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
