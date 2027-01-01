//! The weight macOS gives text, as an outset of glyph outlines.
//!
//! macOS widens text by a square of `min(k * ppem, 0.6)` device pixels, where
//! `k` depends on the luminance of the text colour: the Minkowski sum of the
//! outline and that square, moved up so that the bottom stays and the top
//! rises. Diagonals and curves get more than stems do.

use crate::outline::{GlyphOutline, OutlineCommand};
use crate::sfnt::bounds_of;

/// Steps of the outset in one em.
const STEPS_PER_EM: f32 = 4096.0;
/// Most device pixels that are added.
const MAX_WIDTH_PX: f32 = 0.6;
/// Coordinates closer than this, in font units, are equal.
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

/// The Minkowski sum of `outline` and a square `outset` / 4096 em wide, moved
/// up by half that width: the bottom stays and the top rises by the whole
/// width. Counters shrink.
///
/// Curves are cut where they turn horizontal or vertical, and straight joins
/// are added. At inner corners these make small loops that overlap the glyph,
/// so the result is to be filled by the nonzero rule.
#[must_use]
pub fn outset_outline(outline: &GlyphOutline, outset: u16) -> GlyphOutline {
    if outset == 0 || outline.commands.is_empty() {
        return outline.clone();
    }
    let half = f64::from(outset) / f64::from(STEPS_PER_EM) * f64::from(outline.units_per_em) / 2.0;
    let contours = contours(&outline.commands);

    // One direction for the whole glyph, so that counters shrink. A glyph
    // with no area counts as clockwise, the TrueType convention.
    let area: f64 = contours.iter().flatten().map(Piece::area).sum();
    let side = if area > 0.0 { 1.0 } else { -1.0 };

    let mut commands = Vec::with_capacity(outline.commands.len() * 2);
    for contour in contours {
        let pieces: Vec<Piece> = contour.into_iter().flat_map(Piece::monotone).collect();
        widen(&pieces, half, side, &mut commands);
    }
    GlyphOutline {
        units_per_em: outline.units_per_em,
        ink_bounds: bounds_of(&commands),
        commands,
    }
}

type Point = [f64; 2];

/// A line, or a quadratic curve if it has a control point.
#[derive(Clone, Copy)]
struct Piece {
    start: Point,
    control: Option<Point>,
    end: Point,
}

impl Piece {
    /// What this piece adds to the signed area of its control polygon,
    /// positive when counter-clockwise (y up).
    fn area(&self) -> f64 {
        let cross = |a: Point, b: Point| (a[0] * b[1] - b[0] * a[1]) / 2.0;
        match self.control {
            Some(c) => cross(self.start, c) + cross(c, self.end),
            None => cross(self.start, self.end),
        }
    }

    /// The piece cut so that x and y each only rise or only fall along it.
    fn monotone(self) -> Vec<Self> {
        let Some(mut control) = self.control else {
            return vec![self];
        };
        let mut cuts: Vec<f64> = (0..2)
            .map(|i| {
                (self.start[i] - control[i]) / (self.start[i] - 2.0 * control[i] + self.end[i])
            })
            .filter(|t| *t > 1e-6 && *t < 1.0 - 1e-6)
            .collect();
        cuts.sort_by(f64::total_cmp);

        let mut pieces = Vec::new();
        let (mut start, mut done) = (self.start, 0.0);
        for cut in cuts {
            let t = (cut - done) / (1.0 - done);
            let mix = |a: Point, b: Point| std::array::from_fn(|i| a[i] + t * (b[i] - a[i]));
            let (first, second): (Point, Point) = (mix(start, control), mix(control, self.end));
            let end = mix(first, second);
            pieces.push(Self {
                start,
                control: Some(first),
                end,
            });
            (start, control, done) = (end, second, cut);
        }
        pieces.push(Self {
            start,
            control: Some(control),
            end: self.end,
        });
        // Rounding must not leave a control point beyond the ends.
        for piece in &mut pieces {
            let (a, b) = (piece.start, piece.end);
            piece.control = piece
                .control
                .map(|c| std::array::from_fn(|i| c[i].clamp(a[i].min(b[i]), a[i].max(b[i]))));
        }
        pieces.retain(|piece| !same(piece.start, piece.end));
        pieces
    }

    /// -1, 0 or 1 for the way x or y goes from one end to the other.
    fn goes(&self, axis: usize) -> f64 {
        let delta = self.end[axis] - self.start[axis];
        if delta.abs() <= SAME_POINT {
            0.0
        } else {
            delta.signum()
        }
    }

    /// The direction at the start, or with `at_end` at the end.
    fn tangent(&self, at_end: bool) -> Point {
        let (from, to) = match self.control {
            Some(c) if at_end && !same(c, self.end) => (c, self.end),
            Some(c) if !at_end && !same(c, self.start) => (self.start, c),
            _ => (self.start, self.end),
        };
        [to[0] - from[0], to[1] - from[1]]
    }
}

fn same(a: Point, b: Point) -> bool {
    (a[0] - b[0]).abs() <= SAME_POINT && (a[1] - b[1]).abs() <= SAME_POINT
}

/// The pieces of each contour, with the line that closes it.
fn contours(commands: &[OutlineCommand]) -> Vec<Vec<Piece>> {
    let mut all = Vec::new();
    let mut pieces: Vec<Piece> = Vec::new();
    let (mut first, mut at) = ([0.0; 2], [0.0; 2]);
    let mut finish = |pieces: &mut Vec<Piece>, first: Point, at: Point| {
        if !same(at, first) {
            pieces.push(Piece {
                start: at,
                control: None,
                end: first,
            });
        }
        if !pieces.is_empty() {
            all.push(std::mem::take(pieces));
        }
    };
    for command in commands {
        let (control, end) = match *command {
            OutlineCommand::MoveTo { x, y } => {
                finish(&mut pieces, first, at);
                first = [x.into(), y.into()];
                at = first;
                continue;
            }
            OutlineCommand::LineTo { x, y } => (None, [x.into(), y.into()]),
            OutlineCommand::QuadTo { cx, cy, x, y } => {
                (Some([cx.into(), cy.into()]), [x.into(), y.into()])
            }
            OutlineCommand::Close => {
                finish(&mut pieces, first, at);
                at = first;
                continue;
            }
        };
        if !same(at, end) || control.is_some_and(|c| !same(at, c)) {
            pieces.push(Piece {
                start: at,
                control,
                end,
            });
            at = end;
        }
    }
    finish(&mut pieces, first, at);
    all
}

/// Which way, -1 or 1 in x and in y, each end of `pieces[i]` moves.
///
/// A piece moves as a whole, away from the glyph. A horizontal or vertical
/// line has one way free at each end: it follows the neighbour there, so that
/// no needless join appears.
fn ways(pieces: &[Piece], i: usize, side: f64) -> [Point; 2] {
    let n = pieces.len();
    let out = |piece: &Piece, axis: usize| {
        let turned = if axis == 0 { side } else { -side };
        piece.goes(1 - axis) * turned
    };
    std::array::from_fn(|end| {
        std::array::from_fn(|axis| {
            let own = out(&pieces[i], axis);
            if own != 0.0 {
                return own;
            }
            let travel = pieces[i].goes(axis);
            let step = if end == 0 { n - 1 } else { 1 };
            // Where the contour turns straight back, the tip gets longer.
            let tip = if end == 0 { -travel } else { travel };
            for k in 1..n {
                let other = &pieces[(i + step * k) % n];
                let way = out(other, axis);
                if way != 0.0 {
                    return way;
                }
                if other.goes(axis) != travel {
                    break;
                }
            }
            tip
        })
    })
}

/// Append one contour, widened by `half` to each side and moved up by `half`.
fn widen(pieces: &[Piece], half: f64, side: f64, commands: &mut Vec<OutlineCommand>) {
    let ways: Vec<[Point; 2]> = (0..pieces.len()).map(|i| ways(pieces, i, side)).collect();
    let moved = |p: Point, way: Point| {
        (
            (p[0] + way[0] * half) as f32,
            (p[1] + way[1] * half + half) as f32,
        )
    };
    let Some(first) = pieces.first() else {
        return;
    };
    let start = moved(first.start, ways[0][0]);
    commands.push(OutlineCommand::MoveTo {
        x: start.0,
        y: start.1,
    });
    let mut at = start;
    let line = |commands: &mut Vec<OutlineCommand>, at: &mut (f32, f32), (x, y): (f32, f32)| {
        if *at != (x, y) {
            commands.push(OutlineCommand::LineTo { x, y });
            *at = (x, y);
        }
    };
    for (i, piece) in pieces.iter().enumerate() {
        let [from, to] = ways[i];
        let (x, y) = moved(piece.end, to);
        match piece.control {
            // A curve that is flat in x or y is a line.
            Some(c) if piece.goes(0) != 0.0 && piece.goes(1) != 0.0 => {
                let (cx, cy) = moved(c, from);
                commands.push(OutlineCommand::QuadTo { cx, cy, x, y });
                at = (x, y);
            }
            _ => line(commands, &mut at, (x, y)),
        }

        let j = (i + 1) % pieces.len();
        let next = ways[j][0];
        if to == next {
            continue;
        }
        if to[0] != next[0] && to[1] != next[1] {
            // Over the corner of the square, in the direction of the turn.
            let (a, b) = (piece.tangent(true), pieces[j].tangent(false));
            let turn = a[0] * b[1] - a[1] * b[0];
            let left = turn > 0.0 || (turn == 0.0 && side > 0.0);
            let corner = if left {
                [-to[1], to[0]]
            } else {
                [to[1], -to[0]]
            };
            line(commands, &mut at, moved(piece.end, corner));
        }
        line(commands, &mut at, moved(pieces[j].start, next));
    }
    // `Close` draws the last line.
    if matches!(commands.last(), Some(OutlineCommand::LineTo { x, y }) if (*x, *y) == start) {
        commands.pop();
    }
    commands.push(OutlineCommand::Close);
}
