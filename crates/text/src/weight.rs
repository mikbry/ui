//! The weight macOS gives text, as an outset of glyph outlines.
//!
//! macOS draws text wider than its outline by `min(k * ppem, 0.6)` device
//! pixels, where `k` depends on the luminance of the text colour. Stems grow
//! evenly to both sides, the bottom stays and the top rises.

use crate::outline::{GlyphOutline, OutlineCommand};
use crate::sfnt::bounds_of;

/// Steps of the outset in one em.
const STEPS_PER_EM: f32 = 4096.0;
/// Most device pixels that are added.
const MAX_WIDTH_PX: f32 = 0.6;
/// Points closer than this, in font units, are one point.
const SAME_POINT: f64 = 1e-3;

/// The outset for text of this colour and size, in 1/4096 em; 0 is none.
///
/// `encoded_luminance` is the relative luminance of the colour encoded back
/// to sRGB, 0 to 1. `ppem` is the font size in device pixels.
#[must_use]
pub fn system_text_outset(encoded_luminance: f32, ppem: f32) -> u16 {
    if !(ppem.is_finite() && ppem > 0.0) {
        return 0;
    }
    // The slack keeps a grey of exactly a threshold in the higher step.
    let level = encoded_luminance * 255.0 + 0.01;
    let k: f32 = if level >= 241.0 {
        0.0311
    } else if level >= 208.0 {
        0.0264
    } else if level >= 165.0 {
        0.0214
    } else if level >= 100.0 {
        0.0166
    } else {
        0.0116
    };
    (k.min(MAX_WIDTH_PX / ppem) * STEPS_PER_EM).round() as u16
}

/// `outline` with its stems wider by `outset` / 4096 em.
///
/// The control polygon of each contour moves out by half of that width, then
/// everything moves up by the same half: the bottom stays and the top rises
/// by the whole width. Counters shrink. The commands keep their number and
/// kinds.
#[must_use]
pub fn outset_outline(outline: &GlyphOutline, outset: u16) -> GlyphOutline {
    if outset == 0 || outline.commands.is_empty() {
        return outline.clone();
    }
    let width = f64::from(outset) / f64::from(STEPS_PER_EM) * f64::from(outline.units_per_em);
    let half = width / 2.0;
    let contours = contours(&outline.commands);

    // One direction for the whole glyph, so that counters shrink. A glyph
    // with no area counts as clockwise, the TrueType convention.
    let area: f64 = contours.iter().map(|c| signed_area(c)).sum();
    let side = if area > 0.0 { 1.0 } else { -1.0 };
    // A sharp corner at the top must not rise more than a flat top does.
    let highest = f64::from(bounds_of(&outline.commands).max_y) + width;

    let mut moved = contours
        .iter()
        .flat_map(|contour| offsets(contour, side * half).into_iter().zip(contour))
        .map(|([dx, dy], &[x, y])| ((x + dx) as f32, (y + dy + half).min(highest) as f32));
    let mut next = || moved.next().expect("one moved point for each point");

    let mut commands = outline.commands.clone();
    for command in &mut commands {
        match command {
            OutlineCommand::MoveTo { x, y } | OutlineCommand::LineTo { x, y } => (*x, *y) = next(),
            OutlineCommand::QuadTo { cx, cy, x, y } => {
                (*cx, *cy) = next();
                (*x, *y) = next();
            }
            OutlineCommand::Close => {}
        }
    }
    GlyphOutline {
        units_per_em: outline.units_per_em,
        ink_bounds: bounds_of(&commands),
        commands,
    }
}

/// The points of each contour, control points too, in drawing order.
fn contours(commands: &[OutlineCommand]) -> Vec<Vec<[f64; 2]>> {
    let mut all = Vec::new();
    let mut current: Vec<[f64; 2]> = Vec::new();
    for command in commands {
        match *command {
            OutlineCommand::MoveTo { x, y } => {
                if !current.is_empty() {
                    all.push(std::mem::take(&mut current));
                }
                current.push([x.into(), y.into()]);
            }
            OutlineCommand::LineTo { x, y } => current.push([x.into(), y.into()]),
            OutlineCommand::QuadTo { cx, cy, x, y } => {
                current.push([cx.into(), cy.into()]);
                current.push([x.into(), y.into()]);
            }
            OutlineCommand::Close => {
                if !current.is_empty() {
                    all.push(std::mem::take(&mut current));
                }
            }
        }
    }
    if !current.is_empty() {
        all.push(current);
    }
    all
}

/// Area of a closed polygon, positive when counter-clockwise (y up).
fn signed_area(points: &[[f64; 2]]) -> f64 {
    let next = points.iter().cycle().skip(1);
    points
        .iter()
        .zip(next)
        .map(|(a, b)| a[0] * b[1] - b[0] * a[1])
        .sum::<f64>()
        / 2.0
}

/// How far each point of a contour moves so that both of its edges end
/// `distance` further out. A negative distance is for clockwise glyphs.
fn offsets(points: &[[f64; 2]], distance: f64) -> Vec<[f64; 2]> {
    let n = points.len();
    let limit = 2.0 * distance.abs();
    (0..n)
        .map(|i| {
            // Direction to the nearest point elsewhere, going `step` around.
            // Repeats of a point find the same two, so they move together.
            let direction = |step: usize| {
                (1..n).find_map(|k| {
                    let other = points[(i + step * k) % n];
                    let d = [other[0] - points[i][0], other[1] - points[i][1]];
                    let length = d[0].hypot(d[1]);
                    (length > SAME_POINT).then(|| [d[0] / length, d[1] / length])
                })
            };
            let (Some(back), Some(ahead)) = (direction(n - 1), direction(1)) else {
                return [0.0; 2];
            };
            let into = [-back[0], -back[1]];
            let (a, b) = ([into[1], -into[0]], [ahead[1], -ahead[0]]);
            let sum = [a[0] + b[0], a[1] + b[1]];
            let spread = 1.0 + a[0] * b[0] + a[1] * b[1];
            // The mitre is `limit` long where `spread` is a half.
            if spread >= 0.5 {
                return [distance * sum[0] / spread, distance * sum[1] / spread];
            }
            let length = sum[0].hypot(sum[1]);
            if length > 1e-6 {
                let reach = limit * distance.signum() / length;
                [reach * sum[0], reach * sum[1]]
            } else {
                // The contour turns straight back: extend the tip.
                [distance.abs() * into[0], distance.abs() * into[1]]
            }
        })
        .collect()
}
