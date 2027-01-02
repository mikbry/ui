//! Pins this crate's WGSL copy of the text coverage curve to `mikui_color`.
//!
//! The constants and the function are extracted from the real `slug.wgsl`
//! and compared, whitespace ignored, with the text built from the
//! `mikui_color` constants, so a changed number or formula fails. The
//! non-text entry points must keep drawing raw coverage.

use mikui_color::{
    TEXT_COVERAGE_DARK_BACKDROP, TEXT_COVERAGE_LIGHT_BACKDROP, TEXT_COVERAGE_MIN_SPREAD,
    TEXT_COVERAGE_POLARITY_EDGE_HIGH, TEXT_COVERAGE_POLARITY_EDGE_LOW,
};

const SLUG: &str = include_str!("../src/slug.wgsl");

fn lit(value: f32) -> String {
    format!("{value:?}")
}

fn strip_whitespace(text: &str) -> String {
    text.chars().filter(|c| !c.is_whitespace()).collect()
}

/// `fn name(` through its matching closing brace.
fn extract_fn<'a>(source: &'a str, name: &str) -> &'a str {
    let needle = format!("fn {name}(");
    assert_eq!(source.matches(&needle).count(), 1, "`{needle}` not unique");
    let start = source.find(&needle).unwrap();
    let open = start + source[start..].find('{').unwrap();
    let mut depth = 0usize;
    for (i, ch) in source[open..].char_indices() {
        match ch {
            '{' => depth += 1,
            '}' => {
                depth -= 1;
                if depth == 0 {
                    return &source[start..open + i + 1];
                }
            }
            _ => {}
        }
    }
    panic!("unbalanced braces in `{name}`");
}

#[test]
fn wgsl_text_coverage_matches_mikui_color() {
    for (name, ty, value) in [
        (
            "TEXT_COVERAGE_LIGHT_BACKDROP",
            "f32",
            lit(TEXT_COVERAGE_LIGHT_BACKDROP),
        ),
        (
            "TEXT_COVERAGE_DARK_BACKDROP",
            "f32",
            lit(TEXT_COVERAGE_DARK_BACKDROP),
        ),
        (
            "TEXT_COVERAGE_POLARITY_EDGE_LOW",
            "f32",
            lit(TEXT_COVERAGE_POLARITY_EDGE_LOW),
        ),
        (
            "TEXT_COVERAGE_POLARITY_EDGE_HIGH",
            "f32",
            lit(TEXT_COVERAGE_POLARITY_EDGE_HIGH),
        ),
        (
            "TEXT_COVERAGE_MIN_SPREAD",
            "f32",
            lit(TEXT_COVERAGE_MIN_SPREAD),
        ),
        ("TEXT_COVERAGE_FLAG", "u32", "2u".to_string()),
    ] {
        let line = format!("const {name}: {ty} = {value};");
        assert_eq!(
            SLUG.lines().filter(|l| l.trim() == line).count(),
            1,
            "slug.wgsl must carry exactly `{line}`"
        );
    }

    let curve = extract_fn(SLUG, "text_coverage_curve");
    assert_eq!(
        strip_whitespace(curve),
        strip_whitespace(
            "fn text_coverage_curve(coverage: f32, text_linear_rgb: vec3<f32>) -> f32 {
                if (coverage <= 0.0 || coverage >= 1.0) {
                    return coverage;
                }
                let lightness = vec3<f32>(0.2126, 0.7152, 0.0722);
                let luminance = dot(text_linear_rgb, lightness);
                let encoded = linear_to_srgb(vec3<f32>(luminance)).x;
                let polarity = smoothstep(TEXT_COVERAGE_POLARITY_EDGE_LOW, TEXT_COVERAGE_POLARITY_EDGE_HIGH, encoded);
                let backdrop = mix(TEXT_COVERAGE_LIGHT_BACKDROP, TEXT_COVERAGE_DARK_BACKDROP, polarity);
                let backdrop_linear = srgb_to_linear(vec3<f32>(backdrop)).x;
                let span = text_linear_rgb - vec3<f32>(backdrop_linear);
                let weighted = lightness * lightness * span;
                let spread = dot(weighted, span);
                if (spread <= TEXT_COVERAGE_MIN_SPREAD) {
                    return coverage;
                }
                let target_linear = srgb_to_linear(mix(vec3<f32>(backdrop), linear_to_srgb(text_linear_rgb), coverage));
                return clamp(dot(weighted, target_linear - vec3<f32>(backdrop_linear)) / spread, 0.0, 1.0);
            }"
        ),
        "slug.wgsl text_coverage_curve"
    );
}

/// Only the `fs_slug_text*` entry points reshape coverage, and only the
/// linear ones: the encoded-sRGB entry points and the debug entry already
/// blend on sRGB channels (or read raw coverage), so they stay raw.
#[test]
fn only_the_linear_text_entry_points_use_the_curve() {
    let call = "slug_color(load_glyph(in.glyph_index), in.font_pos, true)";
    for (entry, curved) in [
        ("fs_slug", false),
        ("fs_slug_text", true),
        ("fs_slug_encode_srgb", false),
        ("fs_slug_clip_masked", false),
        ("fs_slug_text_clip_masked", true),
        ("fs_slug_encode_srgb_clip_masked", false),
    ] {
        let body = extract_fn(SLUG, entry);
        assert_eq!(body.contains(call), curved, "{entry}");
        assert!(body.contains("slug_color("), "{entry}");
    }
    // The curve has one caller, gated on the instance's text flag.
    // It takes the colour's alpha too, which is then in no other factor.
    assert_eq!(SLUG.matches("text_coverage_curve(").count(), 2);
    assert_eq!(
        SLUG.matches(
            "return vec4<f32>(g.color.rgb, text_coverage_curve(outer * g.color.a, g.color.rgb));"
        )
        .count(),
        1
    );
    let color = extract_fn(SLUG, "slug_color");
    assert!(color.contains("text_curve && (g.fill_rule & TEXT_COVERAGE_FLAG) != 0u"));
}
