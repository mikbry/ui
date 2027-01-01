//! The weight of text against what macOS draws, and the outset of outlines.

use std::sync::Arc;

use mikui_text::{
    outset_outline, system_text_outset, GlyphOutline, OutlineBounds, OutlineCommand as C, SfntFace,
};

const MACOS: &str = include_str!("fixtures/macos-text-weight.json");
const INK: &str = include_str!("fixtures/macos-text-ink.json");
const EDGES: &str = include_str!("fixtures/macos-text-edges.json");
const LATO: &[u8] = include_bytes!("fixtures/lato/Lato-Regular.ttf");
const LATO_ITALIC: &[u8] = include_bytes!("fixtures/lato/Lato-Italic.ttf");
const ABEL: &[u8] = include_bytes!("fixtures/abel/Abel-Regular.ttf");
const AMIRI: &[u8] = include_bytes!("fixtures/amiri/Amiri-Regular.ttf");

fn face(bytes: &[u8]) -> SfntFace {
    SfntFace::parse(Arc::from(bytes.to_vec()), 0).expect("fixture decodes")
}

fn glyph(face: &SfntFace, ch: char) -> GlyphOutline {
    face.glyph_outline(face.glyph_index(ch).expect("mapped"))
        .expect("decodes")
}

/// Rec. 709 luminance of an sRGB colour, encoded back to sRGB.
fn encoded_luminance(rgb: [f32; 3]) -> f32 {
    let [r, g, b] = rgb.map(|c| {
        if c <= 0.04045 {
            c / 12.92
        } else {
            ((c + 0.055) / 1.055).powf(2.4)
        }
    });
    let y = 0.2126 * r + 0.7152 * g + 0.0722 * b;
    if y <= 0.003_130_8 {
        y * 12.92
    } else {
        1.055 * y.powf(1.0 / 2.4) - 0.055
    }
}

/// The text after `"name":`, up to the next of `end`.
fn field<'a>(sample: &'a str, name: &str, end: char) -> &'a str {
    let rest = &sample[sample.find(name).expect("field") + name.len()..];
    let rest = rest.trim_start_matches(['"', ':', ' ', '\n', '[']);
    rest[..rest.find(end).unwrap_or(rest.len())].trim()
}

/// `(colour, ppem, added width in px)` of every sample.
fn samples() -> Vec<([f32; 3], f32, f32)> {
    let list = &MACOS[MACOS.find("\"samples\"").expect("samples")..];
    list.split('{')
        .skip(1)
        .map(|sample| {
            let colour: Vec<f32> = field(sample, "color", ']')
                .split(',')
                .map(|v| v.trim().parse().expect("colour"))
                .collect();
            let ppem = field(sample, "ppem", ',').parse().expect("ppem");
            let added = field(sample, "added_px", '}').parse().expect("added_px");
            ([colour[0], colour[1], colour[2]], ppem, added)
        })
        .collect()
}

/// The contours as closed polylines, curves finely divided.
fn polylines(outline: &GlyphOutline) -> Vec<Vec<[f64; 2]>> {
    flattened(outline, 512)
}

fn flattened(outline: &GlyphOutline, steps: u32) -> Vec<Vec<[f64; 2]>> {
    let mut all: Vec<Vec<[f64; 2]>> = Vec::new();
    for command in &outline.commands {
        match *command {
            C::MoveTo { x, y } => all.push(vec![[x.into(), y.into()]]),
            C::LineTo { x, y } => all.last_mut().unwrap().push([x.into(), y.into()]),
            C::QuadTo { cx, cy, x, y } => {
                let line = all.last_mut().unwrap();
                let a = *line.last().unwrap();
                let (b, c) = ([cx.into(), cy.into()], [x.into(), y.into()]);
                for step in 1..=steps {
                    let t = f64::from(step) / f64::from(steps);
                    let u = 1.0 - t;
                    line.push(std::array::from_fn(|i: usize| {
                        let (b, c): ([f64; 2], [f64; 2]) = (b, c);
                        u * u * a[i] + 2.0 * u * t * b[i] + t * t * c[i]
                    }));
                }
            }
            _ => {}
        }
    }
    all
}

/// Where the outline crosses the line on which `axis` is `at`, sorted.
fn crossings(outline: &GlyphOutline, axis: usize, at: f64) -> Vec<f64> {
    let other = 1 - axis;
    let mut found = Vec::new();
    for line in polylines(outline) {
        for i in 0..line.len() {
            let (a, b) = (line[i], line[(i + 1) % line.len()]);
            if (a[axis] <= at) != (b[axis] <= at) {
                let t = (at - a[axis]) / (b[axis] - a[axis]);
                found.push(a[other] + t * (b[other] - a[other]));
            }
        }
    }
    found.sort_by(f64::total_cmp);
    found
}

/// Left and right edge of the left stem of an H, a quarter up the cap height.
fn left_stem(outline: &GlyphOutline, cap_height: f32) -> (f64, f64) {
    let xs = crossings(outline, 1, f64::from(cap_height) / 4.0);
    (xs[0], xs[1])
}

#[test]
fn the_added_stem_width_is_the_one_of_macos() {
    let h = glyph(&face(LATO), 'H');
    let cap = h.ink_bounds.max_y;
    let (left, right) = left_stem(&h, cap);
    let samples = samples();
    assert_eq!(samples.len(), 366);
    let mut worst = (0.0_f64, String::new());
    for (colour, ppem, added) in samples {
        let outset = system_text_outset(encoded_luminance(colour), ppem);
        let (l, r) = left_stem(&outset_outline(&h, outset), cap);
        let px = ((r - l) - (right - left)) * f64::from(ppem) / f64::from(h.units_per_em);
        let difference = (px - f64::from(added)).abs();
        if difference >= worst.0 {
            worst = (
                difference,
                format!("colour {colour:?} ppem {ppem}: {px:.4} px, macOS {added} px"),
            );
        }
    }
    println!("worst difference {:.4} px: {}", worst.0, worst.1);
    assert!(
        worst.0 <= 0.03,
        "worst difference {:.4} px: {}",
        worst.0,
        worst.1
    );
}

#[test]
fn a_grey_of_a_threshold_takes_the_higher_step() {
    let ppem = 16.0;
    let outset = |level: u8| {
        let grey = f32::from(level) / 255.0;
        system_text_outset(encoded_luminance([grey; 3]), ppem)
    };
    // k x 4096, rounded, of the five steps.
    let steps = [48, 68, 88, 108, 127];
    for (i, level) in [100_u8, 165, 208, 241].into_iter().enumerate() {
        assert_eq!(outset(level - 1), steps[i], "below {level}");
        assert_eq!(outset(level), steps[i + 1], "at {level}");
        assert_eq!(
            system_text_outset(f32::from(level) / 255.0, ppem),
            steps[i + 1]
        );
    }
    assert_eq!(outset(0), 48);
    assert_eq!(outset(255), 127);
}

#[test]
fn the_width_stops_at_six_tenths_of_a_pixel() {
    // 0.6 / 120 em.
    assert_eq!(system_text_outset(0.0, 120.0), 20);
    assert_eq!(system_text_outset(1.0, 1.0e9), 0);
    for ppem in [0.0, -12.0, f32::NAN, f32::INFINITY] {
        assert_eq!(system_text_outset(1.0, ppem), 0, "{ppem}");
    }
}

#[test]
fn an_h_grows_evenly_keeps_its_bottom_and_rises() {
    let h = glyph(&face(LATO), 'H');
    let cap = h.ink_bounds.max_y;
    let middle = f64::from(h.ink_bounds.min_x + h.ink_bounds.max_x) / 2.0;
    for ppem in [24.0_f32, 36.0] {
        let scale = f64::from(ppem) / f64::from(h.units_per_em);
        let w = 0.0116 * f64::from(ppem);
        let heavy = outset_outline(&h, system_text_outset(0.0, ppem));
        let (l0, r0) = left_stem(&h, cap);
        let (l1, r1) = left_stem(&heavy, cap);
        let (left, right) = ((l0 - l1) * scale, (r1 - r0) * scale);
        assert!(left > 0.0 && right > 0.0, "{ppem}: {left} {right}");
        assert!((left - right).abs() <= 0.005, "{ppem}: {left} {right}");

        let (old, new) = (h.ink_bounds, heavy.ink_bounds);
        assert!((f64::from(new.min_y - old.min_y) * scale).abs() <= 0.005);
        assert!((f64::from(new.max_y - old.max_y) * scale - w).abs() <= 0.005);
        let (bar0, bar1) = (crossings(&h, 0, middle), crossings(&heavy, 0, middle));
        let grown = ((bar1[1] - bar1[0]) - (bar0[1] - bar0[0])) * scale;
        assert!((grown - w).abs() <= 0.005, "{ppem}: bar {grown}, {w}");
    }
}

/// Every contour of `outline`, run the other way.
fn reversed(outline: &GlyphOutline) -> GlyphOutline {
    let mut commands = Vec::new();
    for contour in outline.commands.split_inclusive(|c| matches!(c, C::Close)) {
        let mut at = Vec::new();
        for command in contour {
            match *command {
                C::MoveTo { x, y } | C::LineTo { x, y } => at.push((None, (x, y))),
                C::QuadTo { cx, cy, x, y } => at.push((Some((cx, cy)), (x, y))),
                _ => {}
            }
        }
        let (x, y) = at.last().expect("points").1;
        commands.push(C::MoveTo { x, y });
        for i in (1..at.len()).rev() {
            let (x, y) = at[i - 1].1;
            commands.push(match at[i].0 {
                Some((cx, cy)) => C::QuadTo { cx, cy, x, y },
                None => C::LineTo { x, y },
            });
        }
        commands.push(C::Close);
    }
    GlyphOutline {
        commands,
        ..outline.clone()
    }
}

/// `(min x, max x)` of each contour, the widest first.
fn widths(outline: &GlyphOutline) -> Vec<(f64, f64)> {
    let mut all: Vec<(f64, f64)> = polylines(outline)
        .iter()
        .map(|line| {
            line.iter().fold((f64::MAX, f64::MIN), |(low, high), p| {
                (low.min(p[0]), high.max(p[0]))
            })
        })
        .collect();
    all.sort_by(|a, b| (b.1 - b.0).total_cmp(&(a.1 - a.0)));
    all
}

#[test]
fn an_o_grows_outside_and_shrinks_inside_whichever_way_it_is_wound() {
    let o = glyph(&face(LATO), 'o');
    let ppem = 36.0_f32;
    let outset = system_text_outset(0.0, ppem);
    assert_eq!(outset, 48);
    let scale = f64::from(ppem) / f64::from(o.units_per_em);
    let half = f64::from(outset) / 4096.0 * f64::from(ppem) / 2.0;
    for outline in [o.clone(), reversed(&o)] {
        let old = widths(&outline);
        let new = widths(&outset_outline(&outline, outset));
        assert_eq!((old.len(), new.len()), (2, 2));
        let grown = [
            old[0].0 - new[0].0,
            new[0].1 - old[0].1,
            new[1].0 - old[1].0,
            old[1].1 - new[1].1,
        ];
        for side in grown {
            assert!((side * scale - half).abs() <= 0.02, "{grown:?}, {half}");
        }
    }
}

fn finite(outline: &GlyphOutline) -> bool {
    outline.commands.iter().all(|command| match *command {
        C::MoveTo { x, y } | C::LineTo { x, y } => x.is_finite() && y.is_finite(),
        C::QuadTo { cx, cy, x, y } => [cx, cy, x, y].iter().all(|v| v.is_finite()),
        _ => true,
    })
}

#[test]
fn every_ascii_glyph_grows_and_stays_near_its_old_bounds() {
    let largest = system_text_outset(1.0, 10.0);
    assert_eq!(largest, 127);
    let mut checked = 0;
    let mut wrong = Vec::new();
    for (name, bytes) in [
        ("Lato Regular", LATO),
        ("Lato Italic", LATO_ITALIC),
        ("Abel", ABEL),
        ("Amiri", AMIRI),
    ] {
        let face = face(bytes);
        for ch in '!'..='~' {
            let Some(id) = face.glyph_index(ch) else {
                continue;
            };
            let old = face.glyph_outline(id).expect("decodes");
            if old.commands.is_empty() {
                continue;
            }
            let new = outset_outline(&old, largest);
            let w = f32::from(largest) / 4096.0 * f32::from(old.units_per_em);
            let h = w / 2.0;
            let (a, b) = (old.ink_bounds, new.ink_bounds);
            // The box of the curves themselves: `a` holds control points too.
            let points: Vec<[f64; 2]> = polylines(&old).concat();
            let edge = |axis: usize, pick: fn(f64, f64) -> f64| {
                points.iter().map(|p| p[axis]).reduce(pick).expect("points") as f32
            };
            let slack = 0.01;
            checked += 1;
            if !finite(&new)
                || !no_empty_command(&new)
                || b != OutlineBounds::of(&new.commands)
                || b.min_x > edge(0, f64::min) + slack
                || b.max_x < edge(0, f64::max) - slack
                || b.max_y < edge(1, f64::max) - slack
                || b.min_x < a.min_x - h - slack
                || b.max_x > a.max_x + h + slack
                || b.min_y < a.min_y - slack
                || b.max_y > a.max_y + w + slack
            {
                wrong.push(format!("{name} {ch:?}: {a:?} to {b:?}, W {w}"));
            }
        }
    }
    assert!(checked >= 370, "only {checked} glyphs");
    assert!(wrong.is_empty(), "{wrong:#?}");
}

fn outline(commands: Vec<C>) -> GlyphOutline {
    GlyphOutline {
        units_per_em: 1000,
        ink_bounds: OutlineBounds::of(&commands),
        commands,
    }
}

#[test]
fn degenerate_outlines_stay_finite() {
    let m = |x, y| C::MoveTo { x, y };
    let l = |x, y| C::LineTo { x, y };
    let cases = [
        // A repeated point, and an end on the first point.
        outline(vec![
            m(0.0, 0.0),
            l(0.0, 100.0),
            l(0.0, 100.0),
            l(100.0, 100.0),
            l(100.0, 0.0),
            l(0.0, 0.0),
            C::Close,
        ]),
        // Two points.
        outline(vec![m(0.0, 0.0), l(100.0, 0.0), C::Close]),
        // One point.
        outline(vec![m(5.0, 5.0), l(5.0, 5.0), C::Close]),
        // No area.
        outline(vec![m(0.0, 0.0), l(50.0, 0.0), l(100.0, 0.0), C::Close]),
        outline(Vec::new()),
    ];
    for case in &cases {
        let heavy = outset_outline(case, 127);
        assert!(finite(&heavy), "{heavy:?}");
        assert!(no_empty_command(&heavy), "{heavy:?}");
        assert_eq!(outset_outline(case, 0), *case);
    }
}

fn no_empty_command(outline: &GlyphOutline) -> bool {
    let mut at = (f32::NAN, f32::NAN);
    outline.commands.iter().all(|command| {
        let (control, end) = match *command {
            C::MoveTo { x, y } => {
                at = (x, y);
                return true;
            }
            C::LineTo { x, y } => (None, (x, y)),
            C::QuadTo { cx, cy, x, y } => (Some((cx, cy)), (x, y)),
            _ => return true,
        };
        let empty = end == at && control.into_iter().all(|c| c == at);
        at = end;
        !empty
    })
}

/// The filled stretches, by the nonzero rule, of the line on which `axis` is
/// `at`.
fn spans(lines: &[Vec<[f64; 2]>], axis: usize, at: f64) -> Vec<(f64, f64)> {
    let other = 1 - axis;
    let mut found = Vec::new();
    for line in lines {
        for i in 0..line.len() {
            let (a, b) = (line[i], line[(i + 1) % line.len()]);
            if (a[axis] <= at) != (b[axis] <= at) {
                let t = (at - a[axis]) / (b[axis] - a[axis]);
                let turn = if a[axis] <= at { 1 } else { -1 };
                found.push((a[other] + t * (b[other] - a[other]), turn));
            }
        }
    }
    found.sort_by(|a, b| a.0.total_cmp(&b.0));
    let (mut winding, mut from) = (0, 0.0);
    let mut filled = Vec::new();
    for (x, turn) in found {
        if winding == 0 {
            from = x;
        }
        winding += turn;
        if winding == 0 {
            filled.push((from, x));
        }
    }
    filled
}

/// The filled area, summed over fine scanlines.
fn filled_area(outline: &GlyphOutline) -> f64 {
    const ROWS: u32 = 4000;
    let bounds = outline.ink_bounds;
    let (low, high) = (f64::from(bounds.min_y), f64::from(bounds.max_y));
    let lines = flattened(outline, 32);
    let step = (high - low) / f64::from(ROWS);
    (0..ROWS)
        .map(|row| {
            let y = low + (f64::from(row) + 0.5) * step;
            spans(&lines, 1, y).iter().map(|(a, b)| b - a).sum::<f64>() * step
        })
        .sum()
}

/// The samples of a data file, and one number of a sample.
fn entries(data: &str) -> impl Iterator<Item = &str> {
    data[data.find("\"samples\"").expect("samples")..]
        .split('{')
        .skip(1)
}

fn number(sample: &str, name: &str) -> f64 {
    let end = |c: char| c == ',' || c == '}';
    let rest = &sample[sample.find(name).expect("field") + name.len()..];
    let rest = rest.trim_start_matches(['"', ':', ' ']);
    rest[..rest.find(end).expect("end")]
        .trim()
        .parse()
        .expect("number")
}

#[test]
fn the_ink_of_a_word_is_the_one_of_macos() {
    let face = face(LATO);
    let word: Vec<GlyphOutline> = "Hamburgefonts".chars().map(|c| glyph(&face, c)).collect();
    let plain: f64 = word.iter().map(filled_area).sum();
    let mut checked = 0;
    let mut wrong = Vec::new();
    for sample in entries(INK) {
        let level = number(sample, "level") as f32;
        let ppem = number(sample, "ppem") as f32;
        let ink = number(sample, "ink");
        let outset = system_text_outset(level, ppem);
        let heavy: f64 = word
            .iter()
            .map(|g| filled_area(&outset_outline(g, outset)))
            .sum();
        let ratio = heavy / plain;
        let line = format!("level {level} ppem {ppem}: {ratio:.4}, macOS {ink}");
        println!("{line}");
        if (ratio - ink).abs() > 0.015 {
            wrong.push(line);
        }
        checked += 1;
    }
    assert_eq!(checked, 8);
    assert!(wrong.is_empty(), "{wrong:#?}");
}

#[test]
fn the_top_the_bottom_and_the_bar_move_as_in_macos() {
    let h = glyph(&face(LATO), 'H');
    let middle = f64::from(h.ink_bounds.min_x + h.ink_bounds.max_x) / 2.0;
    let bar = |outline: &GlyphOutline| {
        let filled = spans(&polylines(outline), 0, middle);
        assert_eq!(filled.len(), 1, "{filled:?}");
        filled[0].1 - filled[0].0
    };
    let mut checked = 0;
    for sample in entries(EDGES) {
        let level = number(sample, "level") as f32;
        let ppem = number(sample, "ppem") as f32;
        let scale = f64::from(ppem) / f64::from(h.units_per_em);
        let heavy = outset_outline(&h, system_text_outset(level, ppem));
        let (old, new) = (h.ink_bounds, heavy.ink_bounds);
        for (name, moved) in [
            ("top_up_px", f64::from(new.max_y - old.max_y)),
            ("bottom_up_px", f64::from(new.min_y - old.min_y)),
            ("bar_added_px", bar(&heavy) - bar(&h)),
        ] {
            let (px, macos) = (moved * scale, number(sample, name));
            assert!(
                (px - macos).abs() <= 0.05,
                "level {level} ppem {ppem} {name}: {px:.4}, macOS {macos}"
            );
        }
        checked += 1;
    }
    assert_eq!(checked, 9);
}

#[test]
fn a_diagonal_stroke_grows_with_its_slope() {
    let v = glyph(&face(LATO), 'v');
    let outset = system_text_outset(1.0, 16.0);
    let half = f64::from(outset) / 4096.0 * f64::from(v.units_per_em) / 2.0;
    let heavy = outset_outline(&v, outset);
    let (old, new) = (polylines(&v), polylines(&heavy));
    let y = f64::from(v.ink_bounds.max_y) * 0.6;
    let row = |lines: &[Vec<[f64; 2]>], y| {
        let filled = spans(lines, 1, y);
        assert_eq!(filled.len(), 2, "{filled:?}");
        filled
    };
    // Each edge is straight here. The outline also rose by half the width.
    let (now, risen) = (row(&old, y), row(&new, y + half));
    let (below, above) = (row(&old, y - 50.0), row(&old, y + 50.0));
    for stroke in 0..2 {
        let left = (above[stroke].0 - below[stroke].0).abs() / 100.0;
        let right = (above[stroke].1 - below[stroke].1).abs() / 100.0;
        assert!(left > 0.1 && right > 0.1, "slopes {left} {right}");
        let grown = (risen[stroke].1 - risen[stroke].0) - (now[stroke].1 - now[stroke].0);
        let expected = half * (2.0 + left + right);
        assert!(
            (grown - expected).abs() <= 0.05,
            "stroke {stroke}: grown {grown}, expected {expected}"
        );
    }
}

fn area(line: &[[f64; 2]]) -> f64 {
    (0..line.len())
        .map(|i| {
            let (a, b) = (line[i], line[(i + 1) % line.len()]);
            (a[0] * b[1] - b[0] * a[1]) / 2.0
        })
        .sum()
}

/// A Minkowski sum with a square of half side h adds to the signed area h times
/// the length of the outline in |dx| + |dy|, and the square once for each
/// contour, taken away for each counter. A wrong join changes that.
#[test]
fn the_area_is_the_one_of_a_sum_with_a_square() {
    let face = face(LATO);
    let outset = system_text_outset(1.0, 10.0);
    let mut wrong = Vec::new();
    for ch in '!'..='~' {
        let old = glyph(&face, ch);
        let half = f64::from(outset) / 4096.0 * f64::from(old.units_per_em) / 2.0;
        let contours = polylines(&old);
        let side = contours.iter().map(|c| area(c)).sum::<f64>().signum();
        let expected: f64 = contours
            .iter()
            .map(|line| {
                let length: f64 = (0..line.len())
                    .map(|i| {
                        let (a, b) = (line[i], line[(i + 1) % line.len()]);
                        (b[0] - a[0]).abs() + (b[1] - a[1]).abs()
                    })
                    .sum();
                let own = area(line) * side;
                own + half * length + 4.0 * half * half * own.signum()
            })
            .sum();
        let new = outset_outline(&old, outset);
        let got: f64 = polylines(&new).iter().map(|c| area(c) * side).sum();
        if (got - expected).abs() > 20.0 {
            wrong.push(format!("{ch:?}: {got:.1}, expected {expected:.1}"));
        }
    }
    assert!(wrong.is_empty(), "{wrong:#?}");
}
