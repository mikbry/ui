//! Colour snapshot (issue #1242).
//!
//! Pins every resolved colour reachable from public API: the shadcn
//! `ColorTokens` palettes, the whole `WgpuTheme` (light and dark), the result
//! of every public style method on it (including the blend-space variants, at
//! both `BlendSpace` values and several backdrops), the high-contrast themes
//! and the shared `HIGH_CONTRAST_COLORS` table, the sRGB transfer functions
//! over all 256 byte values, and `linear_alpha_for_srgb_blend` over a grid.
//! Every `f32` is printed with `{:?}` (shortest round-trip), so the printed
//! value is the exact bit pattern.
//!
//! The golden is generated on macOS, and on macOS the comparison is exact,
//! byte for byte. On other platforms the line structure and every non-float
//! token must still match exactly, and each float pair may differ by at most
//! [`MAX_ULPS`] units in the last place. The values go through `powf`/`cbrt`, which come from the platform's
//! libm, and macOS and glibc round some inputs one ULP apart (for example
//! `srgb_to_linear(71.0 / 255.0)` is `0.06301004` on macOS and `0.06301003`
//! on Linux). A move of the code into another crate keeps the same libm, so
//! a real change shows up far above that bound. The
//! `linear_alpha_for_srgb_blend` grid divides differences of linear values,
//! which turns those ULPs into more ULPs of the result, so its lines get a
//! bound propagated from the printed inputs (see `solver_lines_match`).
//!
//! Why: #1242 moves the colour code (Oklch, transfer functions, oklch->sRGB,
//! contrast, blend space) into its own crate. That move must not change any
//! value, and this test, written against public API that survives the move,
//! is the proof.
//!
//! Regenerate with `MIKUI_UPDATE_COLOUR_SNAPSHOT=1 cargo test -p mikui-graphics
//! --test colour_snapshot`. A regenerated golden in a move PR means a colour
//! changed: that is a bug in the move, not a snapshot to refresh.
//!
//! The dump is identical with default features and `--no-default-features`
//! (both are tested against the same golden).

use mikui_graphics::theme::{
    BadgeSize, BadgeVariant, ButtonSize, ButtonVariant, TextVariant, ToastVariant, WgpuTheme,
};
use mikui_graphics::types::{linear_alpha_for_srgb_blend, linear_to_srgb, srgb_to_linear, Color};
use mikui_graphics::BlendSpace;
use std::fmt::Debug;
use std::fmt::Write as _;

const GOLDEN: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/snapshots/colours.txt");

const BUTTON_VARIANTS: [ButtonVariant; 6] = [
    ButtonVariant::Default,
    ButtonVariant::Destructive,
    ButtonVariant::Outline,
    ButtonVariant::Secondary,
    ButtonVariant::Ghost,
    ButtonVariant::Link,
];
const BUTTON_SIZES: [ButtonSize; 4] = [
    ButtonSize::Default,
    ButtonSize::Sm,
    ButtonSize::Lg,
    ButtonSize::Icon,
];
const BADGE_VARIANTS: [BadgeVariant; 6] = [
    BadgeVariant::Default,
    BadgeVariant::Destructive,
    BadgeVariant::Outline,
    BadgeVariant::Secondary,
    BadgeVariant::Ghost,
    BadgeVariant::Link,
];
const BADGE_SIZES: [BadgeSize; 2] = [BadgeSize::Default, BadgeSize::Sm];
const TOAST_VARIANTS: [ToastVariant; 4] = [
    ToastVariant::Info,
    ToastVariant::Success,
    ToastVariant::Warning,
    ToastVariant::Destructive,
];
const TEXT_VARIANTS: [TextVariant; 5] = [
    TextVariant::Heading,
    TextVariant::Subheading,
    TextVariant::Body,
    TextVariant::Muted,
    TextVariant::Caption,
];
const BLEND_SPACES: [BlendSpace; 2] = [BlendSpace::Linear, BlendSpace::SrgbDirect];
const BACKDROPS: [Color; 4] = [
    Color {
        r: 1.0,
        g: 1.0,
        b: 1.0,
        a: 1.0,
    },
    Color {
        r: 0.0,
        g: 0.0,
        b: 0.0,
        a: 1.0,
    },
    Color {
        r: 0.5,
        g: 0.5,
        b: 0.5,
        a: 1.0,
    },
    Color {
        r: 0.2,
        g: 0.4,
        b: 0.8,
        a: 0.5,
    },
];
const VIEWPORT_WIDTHS: [f32; 2] = [320.0, 1280.0];
const SOLVER_HEADER: &str = "== linear_alpha_for_srgb_blend (fg grey, bg grey, css alpha)";

struct Doc {
    out: String,
    sections: usize,
}

impl Doc {
    fn section(&mut self, header: &str, value: &dyn Debug) {
        self.sections += 1;
        writeln!(self.out, "== {header}").unwrap();
        writeln!(self.out, "{value:#?}").unwrap();
    }
}

fn theme_sections(doc: &mut Doc, name: &str, theme: &WgpuTheme) {
    doc.section(&format!("{name} WgpuTheme"), theme);
    doc.section(&format!("{name} panel_compact"), &theme.panel_compact());
    doc.section(&format!("{name} title_style"), &theme.title_style());
    doc.section(&format!("{name} body_style"), &theme.body_style());
    doc.section(&format!("{name} panel_style"), &theme.panel_style());
    doc.section(
        &format!("{name} glass_panel_style"),
        &theme.glass_panel_style(),
    );
    doc.section(&format!("{name} card"), &theme.card());
    doc.section(&format!("{name} card_elevated"), &theme.card_elevated());
    doc.section(&format!("{name} image"), &theme.image());
    doc.section(
        &format!("{name} scroll_area_container"),
        &theme.scroll_area_container(),
    );
    doc.section(&format!("{name} card_selected"), &theme.card_selected());
    doc.section(&format!("{name} slider"), &theme.slider());
    doc.section(&format!("{name} toggle"), &theme.toggle());
    doc.section(&format!("{name} checkbox"), &theme.checkbox());
    doc.section(&format!("{name} radio_group"), &theme.radio_group());
    doc.section(
        &format!("{name} segmented_select"),
        &theme.segmented_select(),
    );
    doc.section(&format!("{name} tabs_list"), &theme.tabs_list());
    doc.section(&format!("{name} select_list"), &theme.select_list());
    doc.section(&format!("{name} progress_bar"), &theme.progress_bar());
    doc.section(&format!("{name} counter_chip"), &theme.counter_chip());
    doc.section(&format!("{name} dialog"), &theme.dialog());
    doc.section(&format!("{name} scrollbar"), &theme.scrollbar());
    doc.section(&format!("{name} swatch"), &theme.swatch());
    doc.section(&format!("{name} tooltip_style"), &theme.tooltip_style());

    for active in [true, false] {
        doc.section(&format!("{name} input({active})"), &theme.input(active));
        doc.section(
            &format!("{name} input_invalid({active})"),
            &theme.input_invalid(active),
        );
        for w in VIEWPORT_WIDTHS {
            doc.section(
                &format!("{name} input_for_viewport({active}, {w:?})"),
                &theme.input_for_viewport(active, w),
            );
            doc.section(
                &format!("{name} input_invalid_for_viewport({active}, {w:?})"),
                &theme.input_invalid_for_viewport(active, w),
            );
        }
        for bs in BLEND_SPACES {
            for (bi, backdrop) in BACKDROPS.iter().enumerate() {
                doc.section(
                    &format!("{name} input_and_blend_space({active}, {bs:?}, backdrop {bi})"),
                    &theme.input_and_blend_space(active, bs, *backdrop),
                );
                for w in VIEWPORT_WIDTHS {
                    doc.section(
                        &format!(
                            "{name} input_for_viewport_and_blend_space({active}, {w:?}, {bs:?}, backdrop {bi})"
                        ),
                        &theme.input_for_viewport_and_blend_space(active, w, bs, *backdrop),
                    );
                    doc.section(
                        &format!(
                            "{name} input_invalid_for_viewport_and_blend_space({active}, {w:?}, {bs:?}, backdrop {bi})"
                        ),
                        &theme
                            .input_invalid_for_viewport_and_blend_space(active, w, bs, *backdrop),
                    );
                }
            }
        }
    }

    for v in BUTTON_VARIANTS {
        for s in BUTTON_SIZES {
            doc.section(
                &format!("{name} button_style({v:?}, {s:?})"),
                &theme.button_style(v, s),
            );
            for bs in BLEND_SPACES {
                for (bi, backdrop) in BACKDROPS.iter().enumerate() {
                    doc.section(
                        &format!(
                            "{name} button_style_for_blend_space({v:?}, {s:?}, {bs:?}, backdrop {bi})"
                        ),
                        &theme.button_style_for_blend_space(v, s, bs, *backdrop),
                    );
                }
            }
        }
    }
    for v in BADGE_VARIANTS {
        for s in BADGE_SIZES {
            doc.section(
                &format!("{name} badge_style({v:?}, {s:?})"),
                &theme.badge_style(v, s),
            );
        }
    }
    for v in TOAST_VARIANTS {
        doc.section(&format!("{name} toast_style({v:?})"), &theme.toast_style(v));
    }
    for v in TEXT_VARIANTS {
        doc.section(&format!("{name} text_style({v:?})"), &theme.text_style(v));
        doc.section(
            &format!("{name} text_style_active({v:?})"),
            &theme.text_style_active(v),
        );
    }
}

fn build_document() -> (String, usize) {
    let mut doc = Doc {
        out: String::new(),
        sections: 0,
    };
    doc.section("light ColorTokens", &mikui_style::ColorTokens::light());
    doc.section("dark ColorTokens", &mikui_style::ColorTokens::dark());
    theme_sections(&mut doc, "light", &WgpuTheme::light());
    theme_sections(&mut doc, "dark", &WgpuTheme::dark());
    doc.section(
        "light WgpuTheme with_high_contrast",
        &WgpuTheme::light().with_high_contrast(),
    );
    doc.section(
        "dark WgpuTheme with_high_contrast",
        &WgpuTheme::dark().with_high_contrast(),
    );
    doc.section("HIGH_CONTRAST_COLORS", &mikui_style::HIGH_CONTRAST_COLORS);
    doc.sections += 1;
    writeln!(doc.out, "{SOLVER_HEADER}").unwrap();
    for fg in [0.0f32, 0.0394, 0.25, 0.5, 0.898, 0.9803, 1.0] {
        for bg in [0.0f32, 0.0394, 0.0905, 0.1494, 0.5, 0.898, 1.0] {
            for alpha in [0.0f32, 0.045, 0.1, 0.15, 0.5, 0.92, 1.0] {
                let grey = |v: f32| Color::rgba(v, v, v, 1.0);
                writeln!(
                    doc.out,
                    "{fg:?} {bg:?} {alpha:?} {:?}",
                    linear_alpha_for_srgb_blend(grey(fg), grey(bg), alpha)
                )
                .unwrap();
            }
        }
    }
    doc.sections += 1;
    writeln!(
        doc.out,
        "== transfer functions (byte, srgb_to_linear, linear_to_srgb)"
    )
    .unwrap();
    for i in 0..=255u32 {
        let x = i as f32 / 255.0;
        writeln!(
            doc.out,
            "{i} {:?} {:?}",
            srgb_to_linear(x),
            linear_to_srgb(x)
        )
        .unwrap();
    }
    (doc.out, doc.sections)
}

#[test]
fn colours_match_golden() {
    let (actual, sections) = build_document();
    if std::env::var("MIKUI_UPDATE_COLOUR_SNAPSHOT").as_deref() == Ok("1") {
        std::fs::write(GOLDEN, &actual).expect("write golden");
        eprintln!("wrote {GOLDEN}: {sections} sections");
        return;
    }
    let golden =
        std::fs::read_to_string(GOLDEN).expect("read golden (see module docs to generate)");
    if cfg!(target_os = "macos") {
        // The golden's own platform: no tolerance at all.
        if let Some((n, (x, y))) = golden
            .lines()
            .zip(actual.lines())
            .enumerate()
            .find(|(_, (x, y))| x != y)
        {
            panic!(
                "colour snapshot differs at line {}:\n  golden: {x:?}\n  actual: {y:?}\n\
                 a colour changed; see the module docs before regenerating",
                n + 1
            );
        }
        assert_eq!(
            golden.lines().count(),
            actual.lines().count(),
            "colour snapshot has a different number of lines"
        );
        return;
    }
    if let Some((n, x, y)) = first_mismatch(&golden, &actual) {
        panic!(
            "colour snapshot differs at line {n}:\n  golden: {x:?}\n  actual: {y:?}\n\
             a colour changed; see the module docs before regenerating"
        );
    }
}

/// Largest distance, in units in the last place, two printed `f32` values may
/// be apart and still match (platform libm rounding; see the module docs).
const MAX_ULPS: u32 = 2;

/// First line (1-based) where `golden` and `actual` differ beyond [`MAX_ULPS`],
/// with both lines (`None` when one document is shorter).
fn first_mismatch<'a>(
    golden: &'a str,
    actual: &'a str,
) -> Option<(usize, Option<&'a str>, Option<&'a str>)> {
    let (mut g, mut a) = (golden.lines(), actual.lines());
    let mut n = 1;
    let mut in_solver = false;
    loop {
        match (g.next(), a.next()) {
            (None, None) => return None,
            (Some(x), Some(y)) => {
                if x.starts_with("== ") {
                    in_solver = x == SOLVER_HEADER;
                }
                let ok = if in_solver {
                    lines_match(x, y) || solver_lines_match(x, y)
                } else {
                    lines_match(x, y)
                };
                if !ok {
                    return Some((n, Some(x), Some(y)));
                }
                n += 1;
            }
            (x, y) => return Some((n, x, y)),
        }
    }
}

/// One `linear_alpha_for_srgb_blend` grid line (`fg bg alpha result`): the
/// inputs must be identical, and the result may differ by the error that
/// [`MAX_ULPS`] of libm rounding in each `srgb_to_linear` value propagates to.
///
/// The solver returns `(L(target) - L(bg)) / (L(fg) - L(bg))`, a ratio of
/// differences, so one ULP in a linear value is divided by `|L(fg) - L(bg)|`
/// and can grow to many ULPs of the (smaller) result: CI saw `0.16629244`
/// on macOS and `0.16629235` on Linux for `fg 0.25, bg 0.898, alpha 0.1`.
/// The bound is computed from the printed inputs, so it stays tight where the
/// division is well conditioned and a real change still fails.
fn solver_lines_match(golden: &str, actual: &str) -> bool {
    let g: Vec<&str> = golden.split(' ').collect();
    let a: Vec<&str> = actual.split(' ').collect();
    if g.len() != 4 || a.len() != 4 || g[..3] != a[..3] {
        return false;
    }
    let parse = |t: &str| t.parse::<f32>().ok().filter(|v| v.is_finite());
    let (Some(fg), Some(bg), Some(alpha), Some(rg), Some(ra)) = (
        parse(g[0]),
        parse(g[1]),
        parse(g[2]),
        parse(g[3]),
        parse(a[3]),
    ) else {
        return false;
    };
    let ulp = |v: f32| {
        let v = v.abs();
        f64::from(f32::from_bits(v.to_bits() + 1)) - f64::from(v)
    };
    let l_fg = srgb_to_linear(fg);
    let l_bg = srgb_to_linear(bg);
    let l_target = srgb_to_linear(fg * alpha + bg * (1.0 - alpha));
    let denom = (f64::from(l_fg) - f64::from(l_bg)).abs();
    if denom < f64::from(f32::EPSILON) {
        // The solver returns `css_alpha` here: no libm in the result.
        return false;
    }
    let k = f64::from(MAX_ULPS);
    let r = f64::from(rg.abs().max(ra.abs()));
    let tol = k * (ulp(l_target) + ulp(l_bg) + r * (ulp(l_fg) + ulp(l_bg))) / denom
        + k * ulp(rg.abs().max(ra.abs()));
    (f64::from(rg) - f64::from(ra)).abs() <= tol
}

/// Same tokens in the same order; a token pair that both print as an `f32`
/// (they contain a `.` or an exponent) may differ by at most [`MAX_ULPS`].
fn lines_match(golden: &str, actual: &str) -> bool {
    if golden == actual {
        return true;
    }
    let (mut g, mut a) = (golden.split(' '), actual.split(' '));
    loop {
        match (g.next(), a.next()) {
            (None, None) => return true,
            (Some(x), Some(y)) if x == y => {}
            (Some(x), Some(y)) => {
                let (x, xs) = split_trailing_comma(x);
                let (y, ys) = split_trailing_comma(y);
                if xs != ys || !floats_within_ulps(x, y) {
                    return false;
                }
            }
            _ => return false,
        }
    }
}

fn split_trailing_comma(token: &str) -> (&str, bool) {
    match token.strip_suffix(',') {
        Some(t) => (t, true),
        None => (token, false),
    }
}

fn floats_within_ulps(x: &str, y: &str) -> bool {
    let is_float = |t: &str| t.contains('.') || t.contains('e');
    if !is_float(x) || !is_float(y) {
        return false;
    }
    let (Ok(x), Ok(y)) = (x.parse::<f32>(), y.parse::<f32>()) else {
        return false;
    };
    if !x.is_finite() || !y.is_finite() {
        return false;
    }
    // Map the bit patterns onto a monotonic integer line (-0.0 == 0.0).
    let ordered = |v: f32| {
        let b = v.to_bits() as i32;
        if b < 0 {
            i64::from(i32::MIN) - i64::from(b)
        } else {
            i64::from(b)
        }
    };
    (ordered(x) - ordered(y)).unsigned_abs() <= u64::from(MAX_ULPS)
}

#[test]
fn one_ulp_libm_rounding_matches_but_a_real_change_does_not() {
    // The CI failure: macOS and glibc `powf` disagree by one ULP here.
    assert!(lines_match(
        "71 0.06301004 0.5642771",
        "71 0.06301003 0.5642771"
    ));
    assert!(lines_match(
        "        r: 0.09052741,",
        "        r: 0.09052742,"
    ));
    // A real colour change, a changed integer, a changed name and a changed
    // structure all still fail.
    assert!(!lines_match(
        "71 0.06301004 0.5642771",
        "71 0.06302004 0.5642771"
    ));
    assert!(!lines_match(
        "71 0.06301004 0.5642771",
        "72 0.06301004 0.5642771"
    ));
    assert!(!lines_match(
        "        r: 0.09052741,",
        "        g: 0.09052741,"
    ));
    assert!(!lines_match(
        "        r: 0.09052741,",
        "        r: 0.09052741"
    ));
    assert!(!lines_match("        a: 1.0,", "        a: 0.9999,"));
    assert!(!lines_match("    0,", "    1,"));
    assert_eq!(
        first_mismatch("a\n0.5\n", "a\n0.5\nextra\n"),
        Some((3, None, Some("extra")))
    );
    assert_eq!(first_mismatch("a\n0.06301004\n", "a\n0.06301003\n"), None);
}

#[test]
fn blend_solver_amplified_libm_rounding_matches_but_a_real_change_does_not() {
    // The CI failure: one-ULP `powf` differences, divided by
    // `L(fg) - L(bg)`, move this result by about six ULPs on Linux.
    let golden = format!("{SOLVER_HEADER}\n0.25 0.898 0.1 0.16629244\n");
    let linux = format!("{SOLVER_HEADER}\n0.25 0.898 0.1 0.16629235\n");
    assert_eq!(first_mismatch(&golden, &linux), None);
    // A real change of the result, or any change of an input, still fails.
    for changed in [
        "0.25 0.898 0.1 0.1663",
        "0.25 0.898 0.1 0.16620000",
        "0.25 0.898 0.15 0.16629244",
        "0.25 0.9 0.1 0.16629244",
    ] {
        let actual = format!("{SOLVER_HEADER}\n{changed}\n");
        assert_eq!(
            first_mismatch(&golden, &actual),
            Some((2, Some("0.25 0.898 0.1 0.16629244"), Some(changed))),
            "{changed}"
        );
    }
    // The solver tolerance applies only inside the solver section.
    let other = "== transfer functions\n0.25 0.898 0.1 0.16629244\n";
    let other_linux = "== transfer functions\n0.25 0.898 0.1 0.16629235\n";
    assert!(first_mismatch(other, other_linux).is_some());
    // Where the solver falls back to `css_alpha` (fg == bg) there is no slack.
    assert!(!solver_lines_match(
        "0.5 0.5 0.1 0.1",
        "0.5 0.5 0.1 0.10000001"
    ));
}
