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

use mikui_text::{GlyphOutline, HintingMode, OutlineBounds, OutlineCommand, SfntFace};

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
            // #660: ':'/';'/'é'/'ñ'/'ü'/'…' are composite glyphs in Lato
            // (':'/';' are two `period` components; the accented letters
            // are a base letter plus an accent; '…' is three dots) —
            // previously an unconditional `glyph_outline` panic here,
            // decodable only once composite-glyph decoding landed. '=' is
            // a plain simple glyph (verified against a raw
            // `numberOfContours` read, not just "decodes without error")
            // and was always decodable; it's swept alongside the others
            // only because it's one of the user's own named repro
            // characters, not because this change touches it.
            .chain(['*', '#', ':', ';', '=', 'é', 'ñ', 'ü', '…'])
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
        .chain(['*', '#', ':', ';', '=', 'é', 'ñ', 'ü', '…'])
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
            .chain(['*', '#', ':', ';', '=', 'é', 'ñ', 'ü', '…'])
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
                while let Some(&(_, last_cmd)) = contour.last() {
                    let last_xy = match last_cmd {
                        OutlineCommand::LineTo { x, y } => Some((x, y)),
                        _ => None, // never pop a closing QuadTo
                    };
                    if contour.len() <= 1 || last_xy != contour_start {
                        break;
                    }
                    contour.pop();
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

/// The Lato-Regular counterpart of `hinting_abel_regression.rs`'s own
/// `hinting_is_unaffected_by_which_on_curve_vertex_a_contour_starts_at` —
/// same invariant (hinting a contour rotated to start at any of its own
/// on-curve vertices must produce identical commands), same every-ASCII-
/// glyph sweep, just against this face's own, differently-shaped glyphs
/// (Abel's `'H'` is the named anchor there; this sweep still covers Lato's
/// own glyphs independently).
///
/// This sweep is also the only permanent guard for the edge-list sort in
/// `hint_outline_with_zones`: deleting just the sort (keeping both
/// rotation fixes in `edges_of_contour`) passes every other test in this
/// PR but fails here, at `Full` `'f'` at 13.7px. Trimming `sizes` below
/// without re-checking that case risks losing that coverage silently.
#[test]
fn hinting_is_unaffected_by_which_on_curve_vertex_a_contour_starts_at() {
    let face = face();
    let units_per_em = face.units_per_em() as f32;
    let zones = face.blue_zones();
    let sizes: [f32; 6] = [8.0, 9.0, 13.7, 20.0, 32.0, 48.2];
    let modes = [
        HintingMode::Normal,
        HintingMode::Full,
        HintingMode::Autohint,
    ];

    for ch in ('A'..='Z')
        .chain('a'..='z')
        .chain('0'..='9')
        .chain(['*', '#', ':', ';', '=', 'é', 'ñ', 'ü', '…'])
    {
        let Some(glyph_id) = face.glyph_index(ch) else {
            continue;
        };
        let outline = face
            .glyph_outline(glyph_id)
            .unwrap_or_else(|e| panic!("{ch:?} must decode: {e}"));
        let contours = contours_as_points_and_segments(&outline);

        for (contour_idx, (points, segments)) in contours.iter().enumerate() {
            if points.len() < 3 {
                continue;
            }
            for &size_px in &sizes {
                let scale = size_px / units_per_em;
                for mode in modes {
                    let base_outline = build_with_one_contour_rotated(
                        outline.units_per_em,
                        outline.ink_bounds,
                        &contours,
                        contour_idx,
                        0,
                    );
                    let base_hinted = mikui_text::hint_outline_with_zones(
                        &base_outline,
                        scale,
                        mode,
                        Some(zones),
                    );
                    let base_segs = &hinted_segments_by_contour(&base_hinted)[contour_idx];

                    for rot in 0..points.len() {
                        let rotated_outline = build_with_one_contour_rotated(
                            outline.units_per_em,
                            outline.ink_bounds,
                            &contours,
                            contour_idx,
                            rot,
                        );
                        let hinted = mikui_text::hint_outline_with_zones(
                            &rotated_outline,
                            scale,
                            mode,
                            Some(zones),
                        );
                        let rotated_segs = &hinted_segments_by_contour(&hinted)[contour_idx];
                        for (j, rotated_seg) in rotated_segs.iter().enumerate().take(segments.len())
                        {
                            let orig_j = (j + rot) % segments.len();
                            assert_eq!(
                                *rotated_seg, base_segs[orig_j],
                                "{mode:?} {ch:?} at {size_px}px, contour {contour_idx} rotated \
                                 to start at vertex {rot}: hinting must be unaffected by which \
                                 on-curve vertex a contour starts at (original segment index \
                                 {orig_j})"
                            );
                        }
                    }
                }
            }
        }
    }
}

/// Mirrors `hinting_abel_regression.rs`'s own `RotatableContour` — see
/// that file for the full doc.
type RotatableContour = (Vec<(f32, f32)>, Vec<OutlineCommand>);

/// Mirrors `hinting_abel_regression.rs`'s own
/// `contours_as_points_and_segments` — see that file for the full doc.
fn contours_as_points_and_segments(outline: &GlyphOutline) -> Vec<RotatableContour> {
    let mut contours = Vec::new();
    let mut points: Vec<(f32, f32)> = Vec::new();
    let mut segments: Vec<OutlineCommand> = Vec::new();
    for &cmd in &outline.commands {
        match cmd {
            OutlineCommand::MoveTo { x, y } => {
                if !points.is_empty() {
                    contours.push((std::mem::take(&mut points), std::mem::take(&mut segments)));
                }
                points.push((x, y));
            }
            OutlineCommand::LineTo { x, y } => {
                points.push((x, y));
                segments.push(cmd);
            }
            OutlineCommand::QuadTo { x, y, .. } => {
                points.push((x, y));
                segments.push(cmd);
            }
            OutlineCommand::Close => {}
            _ => unreachable!("outline decoder only ever emits the four variants above"),
        }
    }
    if !points.is_empty() {
        contours.push((points, segments));
    }
    for (points, segments) in &mut contours {
        let mut closing_segment = None;
        while points.len() > 1 && points.last() == points.first() {
            points.pop();
            closing_segment = segments.pop();
        }
        segments.push(closing_segment.unwrap_or_else(|| {
            let (x, y) = points[0];
            OutlineCommand::LineTo { x, y }
        }));
        assert_eq!(
            points.len(),
            segments.len(),
            "canonicalization must yield equal lengths"
        );
    }
    contours
}

/// Mirrors `hinting_abel_regression.rs`'s own
/// `build_with_one_contour_rotated` — see that file for the full doc.
fn build_with_one_contour_rotated(
    units_per_em: u16,
    ink_bounds: OutlineBounds,
    contours: &[RotatableContour],
    rotate_ci: usize,
    rot: usize,
) -> GlyphOutline {
    let mut commands = Vec::new();
    for (ci, (points, segments)) in contours.iter().enumerate() {
        let (mut pts, mut segs) = (points.clone(), segments.clone());
        if ci == rotate_ci {
            pts.rotate_left(rot);
            segs.rotate_left(rot);
        }
        commands.push(OutlineCommand::MoveTo {
            x: pts[0].0,
            y: pts[0].1,
        });
        commands.extend(segs);
        commands.push(OutlineCommand::Close);
    }
    GlyphOutline {
        units_per_em,
        ink_bounds,
        commands,
    }
}

/// Mirrors `hinting_abel_regression.rs`'s own `hinted_segments_by_contour`
/// — see that file for the full doc.
fn hinted_segments_by_contour(hinted: &GlyphOutline) -> Vec<Vec<OutlineCommand>> {
    let mut out = Vec::new();
    let mut cur = Vec::new();
    for &cmd in &hinted.commands {
        match cmd {
            OutlineCommand::MoveTo { .. } => {
                if !cur.is_empty() {
                    out.push(std::mem::take(&mut cur));
                }
            }
            OutlineCommand::LineTo { .. } | OutlineCommand::QuadTo { .. } => cur.push(cmd),
            OutlineCommand::Close => {}
            _ => unreachable!("outline decoder only ever emits the four variants above"),
        }
    }
    if !cur.is_empty() {
        out.push(cur);
    }
    out
}

/// A sixth review's own repro: a smooth curve's own extremum is a single
/// on-curve point with no x-span of its own, so `edges_of_contour`'s stem
/// pairing (`pair_stems`'s strict x-overlap check) could never match two
/// such extrema against each other — even when they're exactly aligned,
/// as an `'O'`’s inner/outer top or bottom always are by construction.
/// Lato-Regular `'O'` at 16px is the reviewer's own repro: the top and
/// bottom strokes are both 168 font units wide by construction (an exact
/// circle's own top/bottom symmetry), but with each extremum's own
/// zero-width edge unable to pair against its counterpart, the top
/// stroke resolved to 2px and the bottom to 1px instead of both
/// matching. Fixed by extending a single-point run's
/// x-span to any adjacent off-curve control point still at its own
/// height — exactly what a smooth tangent point actually looks like in
/// the raw outline — giving the overlap check a real span to compare
/// against. Checked under every stem-pairing mode (`Light` never pairs
/// stems at all, so it has nothing to assert here) across `SIZES_PX`;
/// `Full`'s own x-axis pass gets the equivalent left/right assertion,
/// since the x-pass runs the identical logic transposed.
#[test]
fn hinting_keeps_an_o_s_top_and_bottom_strokes_the_same_width_as_each_other() {
    let face = face();
    let units_per_em = face.units_per_em() as f32;
    let zones = face.blue_zones();
    let glyph_id = face.glyph_index('O').expect("Lato has 'O'");
    let outline = face.glyph_outline(glyph_id).expect("'O' decodes");

    let outer_top = (800.0, 1449.0);
    let inner_top = (800.0, 1281.0);
    let inner_bottom = (800.0, 153.0);
    let outer_bottom = (800.0, -15.0);
    let outer_right = (1507.0, 716.0);
    let inner_right = (1308.0, 716.0);
    let outer_left = (94.0, 716.0);
    let inner_left = (292.0, 716.0);

    let hinted_xy = |hinted: &GlyphOutline, target: (f32, f32)| -> (f32, f32) {
        let idx = outline
            .commands
            .iter()
            .position(|c| match *c {
                OutlineCommand::MoveTo { x, y } | OutlineCommand::LineTo { x, y } => {
                    (x, y) == target
                }
                OutlineCommand::QuadTo { x, y, .. } => (x, y) == target,
                _ => false,
            })
            .unwrap_or_else(|| panic!("target {target:?} not found in 'O'"));
        match hinted.commands[idx] {
            OutlineCommand::MoveTo { x, y } | OutlineCommand::LineTo { x, y } => (x, y),
            OutlineCommand::QuadTo { x, y, .. } => (x, y),
            _ => panic!("expected a point command"),
        }
    };

    for &size_px in &SIZES_PX {
        let scale = size_px / units_per_em;
        for mode in [
            HintingMode::Normal,
            HintingMode::Full,
            HintingMode::Autohint,
        ] {
            let hinted = mikui_text::hint_outline_with_zones(&outline, scale, mode, Some(zones));
            let top_px =
                (hinted_xy(&hinted, outer_top).1 - hinted_xy(&hinted, inner_top).1) * scale;
            let bottom_px =
                (hinted_xy(&hinted, inner_bottom).1 - hinted_xy(&hinted, outer_bottom).1) * scale;
            assert!(
                (top_px - bottom_px).abs() < 0.01,
                "{mode:?} 'O' at {size_px}px: top stroke {top_px}px must match bottom stroke \
                 {bottom_px}px (both 168 font units wide by construction)"
            );
            if mode == HintingMode::Full {
                let right_px =
                    (hinted_xy(&hinted, outer_right).0 - hinted_xy(&hinted, inner_right).0) * scale;
                let left_px =
                    (hinted_xy(&hinted, inner_left).0 - hinted_xy(&hinted, outer_left).0) * scale;
                assert!(
                    (right_px - left_px).abs() < 0.01,
                    "Full 'O' at {size_px}px: right stroke {right_px}px must match left stroke \
                     {left_px}px"
                );
            }
        }
    }
}

/// Each contour's own ink y-range (`min, max`), in contour order —
/// `':'`/`';'` each have two or three stacked contours (two round dots, or
/// a dot plus a comma-tail), and `'='` has two stacked horizontal bars;
/// this is what "stayed separate" below actually measures, per contour,
/// rather than the whole glyph's single outer bounding box (which two
/// adjacent-but-distinct features could share without ever touching).
fn contour_y_ranges(outline: &GlyphOutline) -> Vec<(f32, f32)> {
    let mut ranges = Vec::new();
    let mut current: Option<(f32, f32)> = None;
    for cmd in &outline.commands {
        match *cmd {
            OutlineCommand::MoveTo { y, .. } | OutlineCommand::LineTo { y, .. } => {
                current = Some(match current {
                    Some((lo, hi)) => (lo.min(y), hi.max(y)),
                    None => (y, y),
                });
            }
            OutlineCommand::QuadTo { cy, y, .. } => {
                current = Some(match current {
                    Some((lo, hi)) => (lo.min(cy).min(y), hi.max(cy).max(y)),
                    None => (cy.min(y), cy.max(y)),
                });
            }
            OutlineCommand::Close => {
                if let Some(range) = current.take() {
                    ranges.push(range);
                }
            }
            _ => unreachable!("outline decoder only ever emits the four variants above"),
        }
    }
    ranges
}

/// #660 acceptance: render `:`, `;` and `=` (every multi-dot/multi-bar
/// glyph the issue's own repro named) at a spread of common text sizes and
/// assert their stacked features — `:`'s two dots, `;`'s dot and
/// comma-tail, `='s two bars — stay separate (no two adjacent features'
/// hinted y-ranges ever overlap or touch) and in their original top-to-
/// bottom order, across every hinted mode. This is the render-adjacent
/// invariant the issue described a `pair_stems` same-contour bug breaking
/// — the actual root cause (composite-glyph decoding, see
/// `SfntFace::glyph_outline`'s own doc and `sfnt_oracle.rs`'s
/// `composite_glyph_outline_parity_for_lato_colon_and_semicolon`) is a
/// decode-time fix, but this is the guard against a *hinting-time*
/// regression doing the same visible damage to these specific glyphs once
/// they actually reach `hint_outline_with_zones` for the first time.
#[test]
fn colon_semicolon_and_equals_keep_their_stacked_features_separate_and_ordered() {
    let face = face();
    let units_per_em = face.units_per_em() as f32;
    let zones = face.blue_zones();
    let sizes: [f32; 9] = [8.0, 9.0, 10.0, 12.0, 13.0, 16.0, 20.0, 24.0, 48.0];

    for ch in [':', ';', '='] {
        let glyph_id = face
            .glyph_index(ch)
            .unwrap_or_else(|| panic!("{ch:?} must be mapped in Lato"));
        let outline = face
            .glyph_outline(glyph_id)
            .unwrap_or_else(|e| panic!("{ch:?} must decode: {e}"));
        let original_ranges = contour_y_ranges(&outline);
        assert!(
            original_ranges.len() >= 2,
            "{ch:?}: expected at least two stacked contours (its whole point), got {}",
            original_ranges.len()
        );
        let mut original_order: Vec<usize> = (0..original_ranges.len()).collect();
        original_order.sort_by(|&a, &b| original_ranges[a].0.total_cmp(&original_ranges[b].0));

        for mode in HINTED_MODES {
            for &size_px in &sizes {
                let scale = size_px / units_per_em;
                let hinted =
                    mikui_text::hint_outline_with_zones(&outline, scale, mode, Some(zones));
                let hinted_ranges = contour_y_ranges(&hinted);
                assert_eq!(
                    hinted_ranges.len(),
                    original_ranges.len(),
                    "{mode:?} {ch:?} at {size_px}px: contour count changed by hinting"
                );

                let mut hinted_order: Vec<usize> = (0..hinted_ranges.len()).collect();
                hinted_order.sort_by(|&a, &b| hinted_ranges[a].0.total_cmp(&hinted_ranges[b].0));
                assert_eq!(
                    original_order, hinted_order,
                    "{mode:?} {ch:?} at {size_px}px: stacked features' top-to-bottom order \
                     changed post-hint"
                );

                for pair in hinted_order.windows(2) {
                    let (_, upper_max) = hinted_ranges[pair[0]];
                    let (lower_min, _) = hinted_ranges[pair[1]];
                    let gap_px = (lower_min - upper_max) * scale;
                    assert!(
                        gap_px > 0.0,
                        "{mode:?} {ch:?} at {size_px}px: two stacked features merged or \
                         overlapped post-hint (gap {gap_px}px) — the exact visual defect #660 \
                         described"
                    );
                }

                // "At the right position" (the user's own acceptance
                // wording, not just "separate"): each feature's hinted
                // center must stay within a grid-fit-sized tolerance of
                // where its unhinted, scaled-to-pixels center was — a
                // justified bound, not an exact match, since every hinted
                // mode deliberately moves ink onto the pixel grid. Both
                // `original_ranges` and `hinted_ranges` already come from
                // the same composite-decoded `outline` (decode happens
                // once, above, outside every `mode`/`size_px` loop), so
                // this specifically guards against *hinting-time* drift —
                // a grid-fit pass nudging a feature somewhere its own
                // geometry doesn't justify — not a decode-time defect in
                // the composite transform itself (a transposed or dropped
                // `dx`/`dy` would show up as a geometry mismatch in
                // `sfnt_oracle.rs`'s oracle-parity tests instead, since
                // those compare the undistorted decoded outline directly).
                const MAX_HINT_SHIFT_PX: f32 = 1.5;
                for (i, &(orig_lo, orig_hi)) in original_ranges.iter().enumerate() {
                    let (hinted_lo, hinted_hi) = hinted_ranges[i];
                    let orig_center_px = (orig_lo + orig_hi) * 0.5 * scale;
                    let hinted_center_px = (hinted_lo + hinted_hi) * 0.5 * scale;
                    let shift_px = (hinted_center_px - orig_center_px).abs();
                    assert!(
                        shift_px <= MAX_HINT_SHIFT_PX,
                        "{mode:?} {ch:?} at {size_px}px: stacked feature {i}'s hinted center \
                         ({hinted_center_px}px) moved {shift_px}px from its unhinted, \
                         scaled position ({orig_center_px}px) — past a single grid-fit's \
                         justified tolerance of {MAX_HINT_SHIFT_PX}px"
                    );
                }
            }
        }
    }
}
