//! Pins the coverage curve text takes on a linear-light blend.

use mikui_color::{
    linear_to_srgb, srgb_to_linear, text_coverage_backdrop, text_coverage_for_linear_blend,
    TEXT_COVERAGE_DARK_BACKDROP, TEXT_COVERAGE_LIGHT_BACKDROP, TEXT_COVERAGE_MIN_SPREAD,
    TEXT_COVERAGE_POLARITY_EDGE_HIGH, TEXT_COVERAGE_POLARITY_EDGE_LOW,
};

fn grey(encoded: f32) -> [f32; 3] {
    let l = srgb_to_linear(encoded);
    [l, l, l]
}

#[test]
fn the_constants_are_pinned() {
    assert_eq!(TEXT_COVERAGE_LIGHT_BACKDROP, 1.0);
    assert_eq!(TEXT_COVERAGE_DARK_BACKDROP, 0.09);
    assert_eq!(TEXT_COVERAGE_POLARITY_EDGE_LOW, 0.47);
    assert_eq!(TEXT_COVERAGE_POLARITY_EDGE_HIGH, 0.57);
    assert_eq!(TEXT_COVERAGE_MIN_SPREAD, 1e-7);
}

#[test]
fn the_backdrop_follows_the_text_colour() {
    assert_eq!(text_coverage_backdrop(0.0), TEXT_COVERAGE_LIGHT_BACKDROP);
    assert_eq!(text_coverage_backdrop(0.47), TEXT_COVERAGE_LIGHT_BACKDROP);
    assert!((text_coverage_backdrop(0.57) - TEXT_COVERAGE_DARK_BACKDROP).abs() < 1e-6);
    assert!((text_coverage_backdrop(1.0) - TEXT_COVERAGE_DARK_BACKDROP).abs() < 1e-6);
    // Halfway through the change the smooth step is at one half.
    let mid = text_coverage_backdrop(0.52);
    assert!((mid - 0.545).abs() < 1e-4, "{mid}");
}

#[test]
fn full_and_empty_coverage_never_change() {
    for text in [0.0, 0.04, 0.45, 0.6, 0.98, 1.0] {
        for coverage in [0.0, 1.0] {
            assert_eq!(
                text_coverage_for_linear_blend(coverage, grey(text)),
                coverage
            );
        }
    }
}

#[test]
fn dark_text_gains_coverage_and_light_text_loses_it() {
    // Values for the Card's two themes, at an edge pixel of 0.1 .. 0.9.
    let dark_text = grey(10.0 / 255.0);
    let light_text = grey(250.0 / 255.0);
    let expected_dark = [0.20543, 0.46348, 0.7697, 0.9394, 0.9866];
    let expected_light = [0.01943, 0.07504, 0.25283, 0.5554, 0.80414];
    for (i, coverage) in [0.1, 0.25, 0.5, 0.75, 0.9].into_iter().enumerate() {
        let dark = text_coverage_for_linear_blend(coverage, dark_text);
        let light = text_coverage_for_linear_blend(coverage, light_text);
        assert!(
            (dark - expected_dark[i]).abs() < 2e-3,
            "dark {coverage}: {dark}"
        );
        assert!(
            (light - expected_light[i]).abs() < 2e-3,
            "light {coverage}: {light}"
        );
        assert!(dark > coverage && light < coverage);
    }
}

#[test]
fn the_curve_is_monotonic() {
    for text in [0.04, 0.3, 0.55, 0.8, 0.98] {
        let mut last = 0.0;
        for step in 1..100 {
            let value = text_coverage_for_linear_blend(step as f32 / 100.0, grey(text));
            assert!(value >= last, "text {text} step {step}");
            last = value;
        }
    }
}

/// The point of the curve: a linear blend of the curved coverage lands on the
/// pixel an sRGB-space blend of the raw coverage gives, for the Card's text
/// on its own page in both themes.
#[test]
fn a_linear_blend_of_the_curve_matches_the_srgb_blend() {
    for (text, page) in [(10.0 / 255.0, 1.0), (250.0 / 255.0, 23.0 / 255.0)] {
        for step in 0..=20 {
            let coverage = step as f32 / 20.0;
            let srgb_blend = page + (text - page) * coverage;
            let curved = text_coverage_for_linear_blend(coverage, grey(text));
            let (text_l, page_l) = (srgb_to_linear(text), srgb_to_linear(page));
            let linear_blend = linear_to_srgb(page_l + (text_l - page_l) * curved);
            // Within one 8-bit level, one and a half for the dark page, whose
            // assumed backdrop (0.09) is a little off its real 23/255.
            assert!(
                (linear_blend - srgb_blend).abs() < 1.5 / 255.0,
                "text {text} coverage {coverage}: {linear_blend} vs {srgb_blend}"
            );
        }
    }
}

/// A colour has one alpha for three channels, so no channel need be exact.
/// For the reference's destructive colour on a light and on a dark page, the
/// curve lands closer in lightness to the sRGB-space blend than raw coverage.
#[test]
fn coloured_text_comes_closer_to_the_srgb_blend() {
    let light = [231.0 / 255.0, 0.0, 11.0 / 255.0];
    let dark = [1.0, 100.0 / 255.0, 103.0 / 255.0];
    let lightness = |c: [f32; 3]| 0.2126 * c[0] + 0.7152 * c[1] + 0.0722 * c[2];
    for (text, page) in [(light, 1.0), (dark, 23.0 / 255.0)] {
        let linear = text.map(srgb_to_linear);
        for step in 1..20 {
            let coverage = step as f32 / 20.0;
            let want = lightness(text.map(|t| page + (t - page) * coverage));
            let page_l = srgb_to_linear(page);
            let error = |alpha: f32| {
                (lightness(linear.map(|t| linear_to_srgb(page_l + (t - page_l) * alpha))) - want)
                    .abs()
            };
            let curved = text_coverage_for_linear_blend(coverage, linear);
            assert!(
                error(curved) < error(coverage),
                "text {text:?} coverage {coverage}: {} vs {}",
                error(curved),
                error(coverage)
            );
        }
    }
}

/// The assumed backdrop passes through the text's own colour where the
/// polarity changes, and a channel can equal it: the curve must neither blow
/// up nor jump there.
#[test]
fn text_close_to_its_assumed_backdrop_stays_well_behaved() {
    // The grey that is its own backdrop.
    let (mut low, mut high) = (
        TEXT_COVERAGE_POLARITY_EDGE_LOW,
        TEXT_COVERAGE_POLARITY_EDGE_HIGH,
    );
    for _ in 0..40 {
        let mid = (low + high) / 2.0;
        if text_coverage_backdrop(mid) > mid {
            low = mid;
        } else {
            high = mid;
        }
    }
    let crossing = low;
    let mut colours = vec![
        grey(crossing),
        // Single channels equal to the light and the dark backdrop.
        [0.0, 0.0, 1.0],
        [1.0, 0.0, 0.0],
        [1.0, 1.0, 1.0],
        [srgb_to_linear(TEXT_COVERAGE_DARK_BACKDROP), 1.0, 1.0],
        grey(TEXT_COVERAGE_DARK_BACKDROP),
        grey(0.999),
    ];
    for step in -200..=200 {
        colours.push(grey(crossing + step as f32 * 1e-5));
    }
    for colour in colours {
        let mut before = 0.0;
        for step in 1..100 {
            let coverage = step as f32 / 100.0;
            let got = text_coverage_for_linear_blend(coverage, colour);
            assert!((0.0..=1.0).contains(&got), "{colour:?} {coverage}: {got}");
            assert!(got >= before, "{colour:?} {coverage}: {got} < {before}");
            before = got;
        }
    }
    for offset in [-2e-3, -2e-4, -2e-5, 0.0, 2e-5, 2e-4, 2e-3] {
        for step in 1..20 {
            let coverage = step as f32 / 20.0;
            let got = text_coverage_for_linear_blend(coverage, grey(crossing + offset));
            // The backdrop moves about nine times as fast as the text here, and
            // the linear alpha differs from coverage by less than their gap.
            let gap = (text_coverage_backdrop(crossing + offset) - (crossing + offset)).abs();
            assert!(
                (got - coverage).abs() <= gap + 1e-3,
                "offset {offset} coverage {coverage}: {got}"
            );
        }
    }
}

/// The shader gives the curve coverage times the colour's alpha: translucent
/// text then lands where a browser blends it, inside a glyph and on its edge.
#[test]
fn translucent_text_lands_on_the_srgb_blend() {
    for (text, page) in [
        (115.0 / 255.0, TEXT_COVERAGE_LIGHT_BACKDROP),
        (10.0 / 255.0, TEXT_COVERAGE_LIGHT_BACKDROP),
        (161.0 / 255.0, TEXT_COVERAGE_DARK_BACKDROP),
        (250.0 / 255.0, TEXT_COVERAGE_DARK_BACKDROP),
    ] {
        for alpha in [0.25, 0.5, 0.7, 1.0] {
            for coverage in [0.1, 0.5, 0.9, 1.0] {
                let share = alpha * coverage;
                let blended = text_coverage_for_linear_blend(share, grey(text));
                let got = linear_to_srgb(
                    srgb_to_linear(text) * blended + srgb_to_linear(page) * (1.0 - blended),
                );
                let want = text * share + page * (1.0 - share);
                assert!(
                    (got - want).abs() < 0.5 / 255.0,
                    "{text} at {alpha}, {coverage}: {got}, not {want}"
                );
                // The colour's alpha after the curve misses, unless it is 1.
                let after = alpha * text_coverage_for_linear_blend(coverage, grey(text));
                let missed = linear_to_srgb(
                    srgb_to_linear(text) * after + srgb_to_linear(page) * (1.0 - after),
                );
                if alpha < 1.0 && coverage == 1.0 {
                    assert!((missed - want).abs() > 6.0 / 255.0, "{text} at {alpha}");
                }
            }
        }
    }
}
