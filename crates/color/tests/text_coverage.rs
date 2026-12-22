//! Pins the coverage curve text takes on a linear-light blend.

use mikui_color::{
    linear_to_srgb, srgb_to_linear, text_coverage_backdrop, text_coverage_for_linear_blend,
    TEXT_COVERAGE_DARK_BACKDROP, TEXT_COVERAGE_LIGHT_BACKDROP, TEXT_COVERAGE_POLARITY_EDGE_HIGH,
    TEXT_COVERAGE_POLARITY_EDGE_LOW,
};

fn grey(encoded: f32) -> [f32; 3] {
    let l = srgb_to_linear(encoded);
    [l, l, l]
}

#[test]
fn the_constants_are_pinned() {
    assert_eq!(TEXT_COVERAGE_LIGHT_BACKDROP, 1.0);
    assert_eq!(TEXT_COVERAGE_DARK_BACKDROP, 0.09);
    assert_eq!(TEXT_COVERAGE_POLARITY_EDGE_LOW, 0.35);
    assert_eq!(TEXT_COVERAGE_POLARITY_EDGE_HIGH, 0.75);
}

#[test]
fn the_backdrop_follows_the_text_colour() {
    assert_eq!(text_coverage_backdrop(0.0), TEXT_COVERAGE_LIGHT_BACKDROP);
    assert_eq!(text_coverage_backdrop(0.35), TEXT_COVERAGE_LIGHT_BACKDROP);
    assert!((text_coverage_backdrop(0.75) - TEXT_COVERAGE_DARK_BACKDROP).abs() < 1e-6);
    assert!((text_coverage_backdrop(1.0) - TEXT_COVERAGE_DARK_BACKDROP).abs() < 1e-6);
    // Halfway through the change the smooth step is at one half.
    let mid = text_coverage_backdrop(0.55);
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
