//! Pins this crate's WGSL copies of the sRGB transfer to `mikui_color`.
//!
//! Each copy is extracted from the real `.wgsl` source and compared, with
//! whitespace ignored, to the WGSL text built from the `mikui_color`
//! constants, so a changed cutoff, exponent or constant fails. The GPU
//! agreement test lives in `mikui-graphics`
//! (`render::colour_transfer_pin`), which owns the GPU test harness.

use mikui_color::{
    SRGB_DECODE_THRESHOLD, SRGB_ENCODE_THRESHOLD, SRGB_GAMMA, SRGB_LINEAR_SLOPE, SRGB_OFFSET,
    SRGB_SCALE,
};

const SLUG: &str = include_str!("../src/slug.wgsl");
const STROKE: &str = include_str!("../src/quadratic_stroke.wgsl");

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

fn count_telltales(text: &str) -> usize {
    ["0.04045", "0.0031308", "12.92", "1.055"]
        .iter()
        .map(|t| text.matches(t).count())
        .sum()
}

#[test]
fn wgsl_transfer_copies_match_mikui_color() {
    let (dec, enc) = (lit(SRGB_DECODE_THRESHOLD), lit(SRGB_ENCODE_THRESHOLD));
    let (slope, off, scale, gamma) = (
        lit(SRGB_LINEAR_SLOPE),
        lit(SRGB_OFFSET),
        lit(SRGB_SCALE),
        lit(SRGB_GAMMA),
    );

    // slug.wgsl: srgb_to_linear
    let slug_decode = extract_fn(SLUG, "srgb_to_linear");
    assert_eq!(
        strip_whitespace(slug_decode),
        strip_whitespace(&format!(
            "fn srgb_to_linear(c: vec3<f32>) -> vec3<f32> {{
                return select(pow((c + {off}) / {scale}, vec3<f32>({gamma})), c / {slope}, c <= vec3<f32>({dec}));
            }}"
        )),
        "slug.wgsl srgb_to_linear"
    );

    // slug.wgsl: linear_to_srgb
    let slug_encode = extract_fn(SLUG, "linear_to_srgb");
    assert_eq!(
        strip_whitespace(slug_encode),
        strip_whitespace(&format!(
            "fn linear_to_srgb(c: vec3<f32>) -> vec3<f32> {{
                let cutoff = c <= vec3<f32>({enc});
                let lo = c * {slope};
                let hi = {scale} * pow(c, vec3<f32>(1.0 / {gamma})) - {off};
                return select(hi, lo, cutoff);
            }}"
        )),
        "slug.wgsl linear_to_srgb"
    );
    // No other place in the file carries the constants.
    assert_eq!(
        count_telltales(SLUG),
        count_telltales(slug_decode) + count_telltales(slug_encode),
        "slug.wgsl carries transfer constants outside the pinned copies"
    );

    // quadratic_stroke.wgsl: the inline encode in fs_stroke_srgb
    let stroke = extract_fn(STROKE, "fs_stroke_srgb");
    let want = strip_whitespace(&format!(
        "let rgb = select({scale} * pow(c, vec3f(1.0 / {gamma})) - {off}, c * {slope}, c <= vec3f({enc}));"
    ));
    assert!(
        strip_whitespace(stroke).contains(&want),
        "quadratic_stroke.wgsl fs_stroke_srgb no longer matches mikui-color"
    );
    assert_eq!(
        count_telltales(STROKE),
        count_telltales(&want),
        "quadratic_stroke.wgsl carries transfer constants outside the pinned copy"
    );
}
