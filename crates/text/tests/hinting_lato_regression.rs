//! #261 real-glyph regression, second font: the same collapse/inversion
//! invariant [`hinting_abel_regression.rs`] sweeps against Abel-Regular,
//! swept here against the licensed Lato fixture instead (already bundled
//! for `sfnt_lato.rs` — see that file's own doc for why Lato specifically).
//!
//! A 2026-12 review caught a real `snap_levels` bug — a give-up's raw
//! fallback position landing on the wrong side of an already-resolved
//! neighbour it was never checked against — using Lato-Regular 'Z' at 9px
//! as its own reproduction, independently of the Abel-specific fixtures
//! `hinting_abel_regression.rs` already covers. Abel alone, however
//! thoroughly swept, would never have caught a bug that's as much about
//! *this specific font's own geometry* at this specific size as it is
//! about the algorithm; a second, differently-shaped real face is the
//! actual regression guard, not a second coincidence.

use std::sync::Arc;

use mikui_text::{GlyphOutline, HintingMode, OutlineCommand, SfntFace};

const LATO: &[u8] = include_bytes!("fixtures/lato/Lato-Regular.ttf");

fn face() -> SfntFace {
    SfntFace::parse(Arc::from(LATO.to_vec().into_boxed_slice()), 0).expect("Lato decodes")
}

/// Every on-curve point's y in traversal order — mirrors
/// `hinting_abel_regression.rs`'s own `on_curve_ys`.
fn on_curve_ys(outline: &GlyphOutline) -> Vec<f32> {
    outline
        .commands
        .iter()
        .filter_map(|cmd| match *cmd {
            OutlineCommand::MoveTo { y, .. }
            | OutlineCommand::LineTo { y, .. }
            | OutlineCommand::QuadTo { y, .. } => Some(y),
            OutlineCommand::Close => None,
            _ => unreachable!("outline decoder only ever emits the four variants above"),
        })
        .collect()
}

/// Every on-curve point's x in traversal order — mirrors
/// `hinting_abel_regression.rs`'s own `on_curve_xs`.
fn on_curve_xs(outline: &GlyphOutline) -> Vec<f32> {
    outline
        .commands
        .iter()
        .filter_map(|cmd| match *cmd {
            OutlineCommand::MoveTo { x, .. }
            | OutlineCommand::LineTo { x, .. }
            | OutlineCommand::QuadTo { x, .. } => Some(x),
            OutlineCommand::Close => None,
            _ => unreachable!("outline decoder only ever emits the four variants above"),
        })
        .collect()
}

/// Every on-curve point's y, alongside whether it is a local y extremum
/// relative to its contour's nearest on-curve neighbours — mirrors
/// `hinting_abel_regression.rs`'s own `on_curve_ys_with_touched`.
fn on_curve_ys_with_touched(outline: &GlyphOutline) -> Vec<(f32, bool)> {
    touched_points(outline, |cmd| match *cmd {
        OutlineCommand::MoveTo { x, y }
        | OutlineCommand::LineTo { x, y }
        | OutlineCommand::QuadTo { x, y, .. } => Some((y, x)),
        OutlineCommand::Close => None,
        _ => unreachable!("outline decoder only ever emits the four variants above"),
    })
}

/// Every on-curve point's x, alongside whether it is a local x extremum —
/// mirrors `hinting_abel_regression.rs`'s own `on_curve_xs_with_touched`.
fn on_curve_xs_with_touched(outline: &GlyphOutline) -> Vec<(f32, bool)> {
    touched_points(outline, |cmd| match *cmd {
        OutlineCommand::MoveTo { x, y }
        | OutlineCommand::LineTo { x, y }
        | OutlineCommand::QuadTo { x, y, .. } => Some((x, y)),
        OutlineCommand::Close => None,
        _ => unreachable!("outline decoder only ever emits the four variants above"),
    })
}

/// Shared traversal/touch logic behind [`on_curve_ys_with_touched`] and
/// [`on_curve_xs_with_touched`], parameterized over which axis to read.
/// `axis` returns `(primary, secondary)` — the coordinate this call
/// reports touch status for, and the other one, carried along only so a
/// closing repeat can be matched on the full point (see below).
fn touched_points(
    outline: &GlyphOutline,
    axis: impl Fn(&OutlineCommand) -> Option<(f32, f32)>,
) -> Vec<(f32, bool)> {
    let mut points: Vec<(f32, f32, bool)> = Vec::new();
    let mut contour_start = 0usize;
    let flush = |points: &mut Vec<(f32, f32, bool)>, contour_start: usize| {
        let total = points.len() - contour_start;
        if total == 0 {
            return;
        }
        // Mirrors `hinting.rs`'s own `touched_on_curve`: a decoded
        // contour's trailing on-curve point(s) can be an exact repeat of
        // its own start (`emit_contour` closes a contour by re-emitting
        // the start's own coordinates as one last on-curve point before
        // `Close`) — drop every trailing repeat before computing cyclic
        // neighbours, then give each dropped repeat the same touched
        // status as the start. A repeat must match the start on *both*
        // axes — matching only this call's own axis isn't enough to tell
        // a genuine repeat from two unrelated points that happen to share
        // one coordinate.
        let (first_primary, first_secondary, _) = points[contour_start];
        let mut n = total;
        while n > 1 {
            let (primary, secondary, _) = points[contour_start + n - 1];
            if primary != first_primary || secondary != first_secondary {
                break;
            }
            n -= 1;
        }
        if n == 1 {
            points[contour_start].2 = true;
        } else {
            let vs: Vec<f32> = points[contour_start..contour_start + n]
                .iter()
                .map(|&(v, _, _)| v)
                .collect();
            for i in 0..n {
                let prev = vs[(i + n - 1) % n];
                let next = vs[(i + 1) % n];
                let v = vs[i];
                points[contour_start + i].2 = (v >= prev && v >= next) || (v <= prev && v <= next);
            }
        }
        for i in n..total {
            points[contour_start + i].2 = points[contour_start].2;
        }
    };
    for cmd in &outline.commands {
        if matches!(cmd, OutlineCommand::MoveTo { .. }) {
            flush(&mut points, contour_start);
            contour_start = points.len();
        }
        if let Some((primary, secondary)) = axis(cmd) {
            points.push((primary, secondary, false));
        }
    }
    flush(&mut points, contour_start);
    let points: Vec<(f32, bool)> = points
        .into_iter()
        .map(|(primary, _, touched)| (primary, touched))
        .collect();
    points
}

/// Mirrors `hinting_abel_regression.rs`'s own `SIZES_PX` — fractional
/// sizes interleaved with integer ones, including `9.0` (the review's own
/// Lato 'Z' repro size), `8.125`/`8.578125` (a second review's own
/// Lato '*'/'#' collapse-not-inversion repro sizes), and `11.5`/`48.2`
/// (Abel's own fractional repro sizes, swept here too so a font-specific
/// coincidence at one of them doesn't hide behind the other font's
/// geometry).
const SIZES_PX: [f32; 22] = [
    8.0, 8.125, 8.3, 8.578125, 9.0, 10.0, 11.0, 11.5, 12.0, 13.0, 13.7, 16.0, 20.0, 20.6, 24.0,
    28.0, 32.0, 40.0, 48.0, 48.2, 64.0, 96.0,
];

const HINTED_MODES: [HintingMode; 4] = [
    HintingMode::Light,
    HintingMode::Normal,
    HintingMode::Full,
    HintingMode::Autohint,
];

const MERGE_DISTANCE_PX: f32 = 0.3;

/// The Lato-Regular counterpart of `hinting_abel_regression.rs`'s own
/// `hinting_never_collapses_or_inverts_two_touched_heights` — same
/// invariant (two touched heights more than `MERGE_DISTANCE_PX` apart in
/// their original positions must never invert order or collapse to near
/// zero post-hint), same every-ASCII-glyph × every-size × every-mode
/// sweep, just against this face's own, differently-shaped glyphs. This is
/// the test that actually reproduces the review's own Lato-Regular 'Z' at
/// 9px finding.
#[test]
fn hinting_never_collapses_or_inverts_two_touched_heights() {
    let face = face();
    let units_per_em = face.units_per_em() as f32;
    let zones = face.blue_zones();

    for mode in HINTED_MODES {
        for ch in ('A'..='Z')
            .chain('a'..='z')
            .chain('0'..='9')
            .chain(['*', '#'])
        {
            let Some(glyph_id) = face.glyph_index(ch) else {
                continue;
            };
            let outline = face
                .glyph_outline(glyph_id)
                .unwrap_or_else(|e| panic!("{ch:?} must decode: {e}"));
            let original = on_curve_ys_with_touched(&outline);
            let touched_indices: Vec<usize> = original
                .iter()
                .enumerate()
                .filter(|&(_, &(_, touched))| touched)
                .map(|(i, _)| i)
                .collect();

            for &size_px in &SIZES_PX {
                let scale = size_px / units_per_em;
                let hinted =
                    mikui_text::hint_outline_with_zones(&outline, scale, mode, Some(zones));
                let hinted_ys = on_curve_ys(&hinted);
                assert_eq!(
                    original.len(),
                    hinted_ys.len(),
                    "{mode:?} {ch:?} at {size_px}px: hinting must not add/remove/reorder \
                     on-curve points"
                );

                for (a, &i) in touched_indices.iter().enumerate() {
                    for &j in &touched_indices[a + 1..] {
                        let (orig_i, _) = original[i];
                        let (orig_j, _) = original[j];
                        let orig_gap_px = (orig_i - orig_j) * scale;
                        if orig_gap_px.abs() <= MERGE_DISTANCE_PX {
                            continue;
                        }
                        let hinted_gap_px = (hinted_ys[i] - hinted_ys[j]) * scale;
                        assert!(
                            orig_gap_px.signum() == hinted_gap_px.signum(),
                            "{mode:?} {ch:?} at {size_px}px: touched heights {orig_i}/{orig_j} \
                             (original gap {orig_gap_px}px) inverted order post-hint \
                             (hinted gap {hinted_gap_px}px)"
                        );
                        assert!(
                            hinted_gap_px.abs() > 0.1,
                            "{mode:?} {ch:?} at {size_px}px: touched heights {orig_i}/{orig_j} \
                             (original gap {orig_gap_px}px, above MERGE_DISTANCE_PX) \
                             collapsed to {hinted_gap_px}px apart post-hint"
                        );
                    }
                }
            }
        }
    }
}

/// The Lato-Regular counterpart of `hinting_abel_regression.rs`'s own
/// `full_mode_never_collapses_or_inverts_two_touched_x_extrema`: `Full`'s
/// x-axis pass must hold the identical collapse/inversion contract on
/// this face's own glyphs too, not just Abel's.
#[test]
fn full_mode_never_collapses_or_inverts_two_touched_x_extrema() {
    let face = face();
    let units_per_em = face.units_per_em() as f32;

    for ch in ('A'..='Z')
        .chain('a'..='z')
        .chain('0'..='9')
        .chain(['*', '#'])
    {
        let Some(glyph_id) = face.glyph_index(ch) else {
            continue;
        };
        let outline = face
            .glyph_outline(glyph_id)
            .unwrap_or_else(|e| panic!("{ch:?} must decode: {e}"));
        let original = on_curve_xs_with_touched(&outline);
        let touched_indices: Vec<usize> = original
            .iter()
            .enumerate()
            .filter(|&(_, &(_, touched))| touched)
            .map(|(i, _)| i)
            .collect();

        for &size_px in &SIZES_PX {
            let scale = size_px / units_per_em;
            let hinted = mikui_text::hint_outline(&outline, scale, HintingMode::Full);
            let hinted_xs = on_curve_xs(&hinted);
            assert_eq!(
                original.len(),
                hinted_xs.len(),
                "Full {ch:?} at {size_px}px: hinting must not add/remove/reorder \
                 on-curve points"
            );

            for (a, &i) in touched_indices.iter().enumerate() {
                for &j in &touched_indices[a + 1..] {
                    let (orig_i, _) = original[i];
                    let (orig_j, _) = original[j];
                    let orig_gap_px = (orig_i - orig_j) * scale;
                    if orig_gap_px.abs() <= MERGE_DISTANCE_PX {
                        continue;
                    }
                    let hinted_gap_px = (hinted_xs[i] - hinted_xs[j]) * scale;
                    assert!(
                        orig_gap_px.signum() == hinted_gap_px.signum(),
                        "Full {ch:?} at {size_px}px: touched x-extrema {orig_i}/{orig_j} \
                         (original gap {orig_gap_px}px) inverted order post-hint \
                         (hinted gap {hinted_gap_px}px)"
                    );
                    assert!(
                        hinted_gap_px.abs() > 0.1,
                        "Full {ch:?} at {size_px}px: touched x-extrema {orig_i}/{orig_j} \
                         (original gap {orig_gap_px}px, above MERGE_DISTANCE_PX) \
                         collapsed to {hinted_gap_px}px apart post-hint"
                    );
                }
            }
        }
    }
}

/// The Lato-Regular counterpart of `hinting_abel_regression.rs`'s own
/// `hinting_is_unaffected_by_a_contour_s_own_closing_repeat` — same
/// invariant (hinting a glyph with vs. without a contour's own literal
/// repeat of its start, see `hinting.rs`'s own `drop_closing_repeats` doc
/// comment, must produce identical commands), same every-ASCII-glyph ×
/// every-size × every-mode sweep, just against this face's own,
/// differently-shaped glyphs.
#[test]
fn hinting_is_unaffected_by_a_contour_s_own_closing_repeat() {
    let face = face();
    let units_per_em = face.units_per_em() as f32;
    let zones = face.blue_zones();
    let mut swept_any_glyph_with_a_repeat = false;

    for mode in HINTED_MODES {
        for ch in ('A'..='Z')
            .chain('a'..='z')
            .chain('0'..='9')
            .chain(['*', '#'])
        {
            let Some(glyph_id) = face.glyph_index(ch) else {
                continue;
            };
            let outline = face
                .glyph_outline(glyph_id)
                .unwrap_or_else(|e| panic!("{ch:?} must decode: {e}"));
            let (deduped, kept_indices) = drop_closing_repeats_from_outline(&outline);
            if kept_indices.len() == outline.commands.len() {
                continue; // no closing repeat in this glyph at all
            }
            swept_any_glyph_with_a_repeat = true;

            for &size_px in &SIZES_PX {
                let scale = size_px / units_per_em;
                let hinted =
                    mikui_text::hint_outline_with_zones(&outline, scale, mode, Some(zones));
                let hinted_deduped =
                    mikui_text::hint_outline_with_zones(&deduped, scale, mode, Some(zones));
                for (deduped_idx, &orig_idx) in kept_indices.iter().enumerate() {
                    assert_eq!(
                        hinted.commands[orig_idx], hinted_deduped.commands[deduped_idx],
                        "{mode:?} {ch:?} at {size_px}px: hinting with vs. without a \
                         contour's own closing repeat must produce identical results \
                         (original command index {orig_idx})"
                    );
                }
            }
        }
    }
    assert!(
        swept_any_glyph_with_a_repeat,
        "expected at least one Lato-Regular glyph in this sweep to have a \
         contour-closing repeat for this test to exercise anything"
    );
}

/// Build a geometrically-equivalent copy of `outline` with every contour's
/// own trailing repeat(s) of its start removed — mirrors
/// `hinting_abel_regression.rs`'s own `drop_closing_repeats_from_outline`.
fn drop_closing_repeats_from_outline(outline: &GlyphOutline) -> (GlyphOutline, Vec<usize>) {
    let mut kept: Vec<(usize, OutlineCommand)> = Vec::new();
    let mut contour_start: Option<(f32, f32)> = None;
    let mut contour: Vec<(usize, OutlineCommand)> = Vec::new();
    for (idx, &cmd) in outline.commands.iter().enumerate() {
        match cmd {
            OutlineCommand::MoveTo { x, y } => {
                contour_start = Some((x, y));
                contour.clear();
                contour.push((idx, cmd));
            }
            OutlineCommand::LineTo { .. } | OutlineCommand::QuadTo { .. } => {
                contour.push((idx, cmd));
            }
            OutlineCommand::Close => {
                loop {
                    let Some(&(_, last_cmd)) = contour.last() else {
                        break;
                    };
                    let last_xy = match last_cmd {
                        OutlineCommand::LineTo { x, y } => Some((x, y)),
                        _ => None, // never pop a closing QuadTo
                    };
                    if contour.len() > 1 && last_xy == contour_start {
                        contour.pop();
                    } else {
                        break;
                    }
                }
                kept.append(&mut contour);
                kept.push((idx, cmd));
            }
            _ => unreachable!("outline decoder only ever emits the four variants above"),
        }
    }
    let kept_indices: Vec<usize> = kept.iter().map(|&(orig_idx, _)| orig_idx).collect();
    let deduped_commands: Vec<OutlineCommand> = kept.into_iter().map(|(_, cmd)| cmd).collect();
    (
        GlyphOutline {
            units_per_em: outline.units_per_em,
            ink_bounds: outline.ink_bounds,
            commands: deduped_commands,
        },
        kept_indices,
    )
}
