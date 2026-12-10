//! #261 real-glyph regression: `hint_outline` must keep the baseline and
//! cap-height *consistent across glyphs* at a given size, and must never
//! let an isolated thin stroke collapse — the two defects synthetic unit
//! tests (a single simple contour, or two contours shaped by hand) didn't
//! catch, but sweeping the real Abel-Regular face did.
//!
//! History (see `hinting.rs`'s own module docs for the algorithm this
//! guards): an early version rendering "Checkpoint 2480" at 13px visibly
//! mangled several glyphs (on-curve/off-curve touch bug). Fixed, a second
//! version cascaded every collision upward through the rest of the glyph,
//! so 'B' (9 touched levels packed into ~5.6px at 8px) rendered its cap-
//! height one or two rows taller than 'H'’s — a whole line of hinted HUD
//! text would look uneven rather than crisper. Neither defect reliably
//! reproduces from hand-built synthetic geometry; this sweeps the real
//! font instead.

use std::sync::Arc;

use mikui_text::{GlyphOutline, HintingMode, OutlineCommand, SfntFace};

const ABEL: &[u8] = include_bytes!("fixtures/abel/Abel-Regular.ttf");

fn face() -> SfntFace {
    SfntFace::parse(Arc::from(ABEL.to_vec().into_boxed_slice()), 0).expect("Abel decodes")
}

/// Every on-curve point's y in traversal order (off-curve `QuadTo` control
/// points are skipped — never touch candidates, see `hinting.rs`'s module
/// docs). `hint_outline` never adds, removes, or reorders commands, so this
/// sequence lines up index-for-index between an outline and its hinted
/// counterpart.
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

const SIZES_PX: [f32; 15] = [
    8.0, 9.0, 10.0, 11.0, 12.0, 13.0, 16.0, 20.0, 24.0, 28.0, 32.0, 40.0, 48.0, 64.0, 96.0,
];

/// Every non-[`HintingMode::None`] mode — every one of them must keep the
/// cap-height/baseline and pairwise non-collapse invariants below, not just
/// `Light`: `Normal`/`Full`/`Autohint` build on the same per-glyph pin (see
/// `hinting.rs`'s own `snap_levels`), just with stem pairing (and, for
/// `Full`/`Autohint`, more) layered on top.
const HINTED_MODES: [HintingMode; 4] = [
    HintingMode::Light,
    HintingMode::Normal,
    HintingMode::Full,
    HintingMode::Autohint,
];

/// Every one of these capitals shares Abel-Regular's exact cap-height
/// (1434 font units) and baseline (0 font units) with no overshoot —
/// confirmed once, offline, against every capital letter's own decoded
/// `ink_bounds` (the rounder letters — C/G/O/Q/S/U — all overshoot both
/// ends by design and are deliberately excluded here).
const FLAT_CAPITALS: &str = "HIELFTDBPRNMAVWXYZ";

#[test]
fn hinting_keeps_every_flat_capitals_cap_height_and_baseline_on_the_same_row_as_h() {
    let face = face();
    let units_per_em = face.units_per_em() as f32;

    for mode in HINTED_MODES {
        for &size_px in &SIZES_PX {
            let scale = size_px / units_per_em;
            let h_outline = face
                .glyph_outline(face.glyph_index('H').expect("Abel has H"))
                .expect("H decodes");
            let h_hinted = mikui_text::hint_outline(&h_outline, scale, mode);
            let h_ys = on_curve_ys(&h_hinted);
            let h_top = h_ys.iter().cloned().fold(f32::MIN, f32::max);
            let h_bottom = h_ys.iter().cloned().fold(f32::MAX, f32::min);

            for ch in FLAT_CAPITALS.chars() {
                let glyph_id = face
                    .glyph_index(ch)
                    .unwrap_or_else(|| panic!("Abel must map {ch:?}"));
                let outline = face
                    .glyph_outline(glyph_id)
                    .unwrap_or_else(|e| panic!("{ch:?} must decode: {e}"));
                let hinted = mikui_text::hint_outline(&outline, scale, mode);
                let ys = on_curve_ys(&hinted);
                let top = ys.iter().cloned().fold(f32::MIN, f32::max);
                let bottom = ys.iter().cloned().fold(f32::MAX, f32::min);

                assert!(
                    (top - h_top).abs() < 1e-3,
                    "{mode:?} {ch:?} at {size_px}px: cap-height hinted to {top}, \
                     but 'H'’s own cap-height hinted to {h_top} — a line of \
                     hinted text must put every flat capital's top on the \
                     same row"
                );
                assert!(
                    (bottom - h_bottom).abs() < 1e-3,
                    "{mode:?} {ch:?} at {size_px}px: baseline hinted to {bottom}, \
                     but 'H'’s own baseline hinted to {h_bottom}"
                );
            }
        }
    }
}

/// Two touched heights within this many **device pixels** of each other
/// (measured between their original, unsnapped positions) are the same
/// visual feature under `hinting.rs`'s own `MERGE_DISTANCE_PX` contract —
/// mirrors that constant's value exactly (re-derived here, not imported,
/// so this stays an independent check of the contract, not a tautological
/// call into the function under test).
const MERGE_DISTANCE_PX: f32 = 0.3;

/// Every on-curve point's y, in traversal order, alongside whether
/// `hinting.rs`'s own `touched_on_curve` would touch it — mirrors
/// [`touched_ys`] but keeps each point's position (so a pairwise check can
/// read the *same* point back out of a hinted outline — `hint_outline`
/// never adds, removes, or reorders commands, so position is stable across
/// the hint) instead of only the flat, order-losing list of touched values.
fn on_curve_ys_with_touched(outline: &GlyphOutline) -> Vec<(f32, bool)> {
    let mut points: Vec<(f32, bool)> = Vec::new();
    let mut contour_start = 0usize;
    let flush = |points: &mut Vec<(f32, bool)>, contour_start: usize| {
        let n = points.len() - contour_start;
        if n == 0 {
            return;
        }
        if n == 1 {
            points[contour_start].1 = true;
            return;
        }
        let ys: Vec<f32> = points[contour_start..].iter().map(|&(y, _)| y).collect();
        for i in 0..n {
            let prev = ys[(i + n - 1) % n];
            let next = ys[(i + 1) % n];
            let y = ys[i];
            points[contour_start + i].1 = (y >= prev && y >= next) || (y <= prev && y <= next);
        }
    };
    for cmd in &outline.commands {
        match *cmd {
            OutlineCommand::MoveTo { y, .. } => {
                flush(&mut points, contour_start);
                contour_start = points.len();
                points.push((y, false));
            }
            OutlineCommand::LineTo { y, .. } | OutlineCommand::QuadTo { y, .. } => {
                points.push((y, false));
            }
            OutlineCommand::Close => {}
            _ => unreachable!("outline decoder only ever emits the four variants above"),
        }
    }
    flush(&mut points, contour_start);
    points
}

/// For every pair of touched points more than [`MERGE_DISTANCE_PX`] apart in
/// their *original* positions (independent features, not an overshoot/same-
/// feature merge), hinting must (a) never invert their order and (b) never
/// collapse their gap to (near) zero. This is the exact invariant an
/// earlier version of `snap_levels` violated two different ways: letting
/// collisions cascade onto every later level (fixed by pinning the
/// lowest/highest height and resolving the rest locally — see
/// [`light_hinting_keeps_every_flat_capitals_cap_height_and_baseline_on_the_same_row_as_h`]
/// above), and letting a resolved height's own collision-avoidance move
/// sail straight past an already-gave-up (unsnapped) neighbour, inverting
/// it (fixed by comparing against that neighbour's *effective*, not just
/// resolved, position). A test that only checks the glyph's own lowest and
/// highest touched height (pinned by construction, so trivially never
/// collapse under *any* implementation) would not have caught either bug —
/// this checks every pair instead.
#[test]
fn hinting_never_collapses_or_inverts_two_touched_heights() {
    let face = face();
    let units_per_em = face.units_per_em() as f32;

    for mode in HINTED_MODES {
        for ch in ('A'..='Z').chain('a'..='z').chain('0'..='9') {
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
                let hinted = mikui_text::hint_outline(&outline, scale, mode);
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

/// `Normal`/`Full`/`Autohint` pair touched edges into stems and snap each
/// pair's width as a whole number of device pixels, instead of letting
/// `Light`'s independent per-point rounding leave the gap wherever it
/// happens to land. These four (glyph, size, stem) fixtures were found by
/// sweeping Abel-Regular's capitals across a size range and diffing
/// `Light` against `Normal`'s output (see `hinting.rs`'s own
/// `snap_stems_and_edges` docs for the algorithm): at `H` 20px, `Light`
/// independently rounds the crossbar's two edges two whole rows apart — a
/// visibly thicker crossbar than the ~1.2px-wide stroke it actually is —
/// while `Normal` preserves it as the single, correctly-rounded row;
/// `F`/`E`/`Z` 24px show the same defect on their own top-bar-to-cap-height
/// stem instead. This is the real test for item 2 of #261's follow-up
/// scope: proving `Normal` differs from `Light` by actually preserving a
/// stem's width, not merely by producing *some* different number.
#[test]
fn normal_mode_preserves_stem_width_where_light_independently_rounds_it_wrong() {
    let face = face();
    let units_per_em = face.units_per_em() as f32;

    // `B`'s own two fixtures are the two cases the #261 follow-up scope
    // named directly: 8px's (0, 123) is the give-up-pair case (two of
    // `B`'s nine touched heights land too close together for independent
    // rounding, so `Light` leaves one raw rather than risk a collision);
    // 9px's (1311, 1434) is the pinned/non-pinned-neighbor-drift case (the
    // non-pinned edge sits far enough from `B`'s own cap-height pin that
    // `Light`'s independent rounding doesn't preserve the stem's width).
    let cases: [(char, f32, f32, f32); 6] = [
        ('H', 20.0, 655.0, 778.0),
        ('F', 24.0, 1311.0, 1434.0),
        ('E', 24.0, 1311.0, 1434.0),
        ('Z', 24.0, 1311.0, 1434.0),
        ('B', 8.0, 0.0, 123.0),
        ('B', 9.0, 1311.0, 1434.0),
    ];

    for (ch, size_px, bottom_y, top_y) in cases {
        let scale = size_px / units_per_em;
        let glyph_id = face
            .glyph_index(ch)
            .unwrap_or_else(|| panic!("Abel must map {ch:?}"));
        let outline = face
            .glyph_outline(glyph_id)
            .unwrap_or_else(|e| panic!("{ch:?} must decode: {e}"));
        let true_width_px = (top_y - bottom_y) * scale;
        let expected_width_px = true_width_px.round().max(1.0);

        let light = mikui_text::hint_outline(&outline, scale, HintingMode::Light);
        let normal = mikui_text::hint_outline(&outline, scale, HintingMode::Normal);
        let light_ys = on_curve_ys(&light);
        let normal_ys = on_curve_ys(&normal);
        assert_ne!(
            light_ys, normal_ys,
            "{ch:?} at {size_px}px: expected Normal's stem pairing to differ from \
             Light's independent rounding for this fixture"
        );

        let original_ys = on_curve_ys(&outline);
        let bottom_idx = original_ys
            .iter()
            .position(|&y| (y - bottom_y).abs() < 1e-3)
            .unwrap_or_else(|| panic!("{ch:?}: expected {bottom_y} among its own on-curve points"));
        let top_idx = original_ys
            .iter()
            .position(|&y| (y - top_y).abs() < 1e-3)
            .unwrap_or_else(|| panic!("{ch:?}: expected {top_y} among its own on-curve points"));

        // This fixture's own stem specifically must be the thing that
        // differs — not just *some* other point elsewhere in the glyph —
        // so `Light`'s own gap for this exact pair must itself fail to
        // match the preserved width.
        let light_gap_px = (light_ys[top_idx] - light_ys[bottom_idx]).abs() * scale;
        assert!(
            (light_gap_px - expected_width_px).abs() > 1e-3,
            "{ch:?} at {size_px}px: expected Light's own gap for this stem \
             ({light_gap_px}px) to differ from the preserved width \
             ({expected_width_px}px) — this fixture doesn't test what it claims to"
        );

        let normal_gap_px = (normal_ys[top_idx] - normal_ys[bottom_idx]).abs() * scale;
        assert!(
            (normal_gap_px - expected_width_px).abs() < 1e-3,
            "{ch:?} at {size_px}px: Normal's stem gap is {normal_gap_px}px, expected \
             exactly {expected_width_px}px (max(1, round({true_width_px})))"
        );
    }
}
