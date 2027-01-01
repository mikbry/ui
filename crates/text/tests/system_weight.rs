//! The weight of text against what macOS draws, and the outset of outlines.

use std::sync::Arc;

use mikui_text::{
    outset_outline, system_text_outset, GlyphOutline, OutlineBounds, OutlineCommand as C, SfntFace,
};

const MACOS: &str = include_str!("fixtures/macos-text-weight.json");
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
    let mut all: Vec<Vec<[f64; 2]>> = Vec::new();
    for command in &outline.commands {
        match *command {
            C::MoveTo { x, y } => all.push(vec![[x.into(), y.into()]]),
            C::LineTo { x, y } => all.last_mut().unwrap().push([x.into(), y.into()]),
            C::QuadTo { cx, cy, x, y } => {
                let line = all.last_mut().unwrap();
                let a = *line.last().unwrap();
                let (b, c) = ([cx.into(), cy.into()], [x.into(), y.into()]);
                for step in 1..=512 {
                    let t = f64::from(step) / 512.0;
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
            let (a, b) = (old.ink_bounds, new.ink_bounds);
            let slack = 0.01;
            checked += 1;
            if !finite(&new)
                || new.commands.len() != old.commands.len()
                || b != OutlineBounds::of(&new.commands)
                || b.min_x > a.min_x + slack
                || b.max_x < a.max_x - slack
                || b.max_y < a.max_y - slack
                || [
                    b.min_x - a.min_x,
                    b.min_y - a.min_y,
                    b.max_x - a.max_x,
                    b.max_y - a.max_y,
                ]
                .iter()
                .any(|d| d.abs() > w + slack)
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
        assert_eq!(heavy.commands.len(), case.commands.len());
        assert_eq!(outset_outline(case, 0), *case);
    }
    // The repeats move with the points they repeat.
    let square = outset_outline(&cases[0], 127);
    assert_eq!(square.commands[1], square.commands[2]);
    let (C::MoveTo { x, y }, C::LineTo { x: ex, y: ey }) = (square.commands[0], square.commands[5])
    else {
        panic!("commands kept their kinds");
    };
    assert_eq!((x, y), (ex, ey));
}
