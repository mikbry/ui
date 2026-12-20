// Present pass: linear intermediate framebuffer -> swapchain surface.
//
// The UI, bitmap-text, and Slug lanes all composite into a linear-space
// `Rgba8Unorm` intermediate target (ADR 0006 §"Color space + blending"), so
// alpha blending happens in physically-correct linear light. This full-screen
// pass writes premultiplied sRGB bytes to the surface. Recover straight RGB
// before applying the OETF so the stored RGB is encode(linear_rgb) * alpha.
// An sRGB attachment applies the OETF on write, so decode the desired bytes
// first when alpha is fractional and the surface composites with alpha.

struct PresentFlags {
    // Four scalar u32 fields match the Rust-side 16-byte uniform.
    encode_srgb: u32,
    transparent: u32,
    _pad1: u32,
    _pad2: u32,
};

@group(0) @binding(0) var src_tex: texture_2d<f32>;
@group(0) @binding(1) var src_sampler: sampler;
@group(0) @binding(2) var<uniform> flags: PresentFlags;

struct VsOut {
    @builtin(position) pos: vec4<f32>,
    @location(0) uv: vec2<f32>,
};

@vertex
fn vs_present(@builtin(vertex_index) vi: u32) -> VsOut {
    // Oversized full-screen triangle covering the whole viewport in one draw.
    var clip = array<vec2<f32>, 3>(
        vec2<f32>(-1.0, -1.0),
        vec2<f32>( 3.0, -1.0),
        vec2<f32>(-1.0,  3.0),
    );
    let p = clip[vi];
    var out: VsOut;
    out.pos = vec4<f32>(p, 0.0, 1.0);
    // NDC (y-up) -> texture uv (y-down): u = x*0.5+0.5, v = 0.5 - y*0.5.
    out.uv = vec2<f32>(p.x * 0.5 + 0.5, 0.5 - p.y * 0.5);
    return out;
}

// linear -> sRGB OETF, matching `types::linear_to_srgb` component-wise.
// Mirrors mikui_color::linear_to_srgb (crates/color/src/srgb.rs); pinned by `wgsl_transfer_copies_match_mikui_color` and `wgsl_transfer_copies_agree_with_mikui_color_on_the_gpu` (crates/graphics/src/render/colour_transfer_pin.rs).
fn linear_to_srgb(c: vec3<f32>) -> vec3<f32> {
    let cutoff = c <= vec3<f32>(0.0031308);
    let lo = c * 12.92;
    let hi = 1.055 * pow(c, vec3<f32>(1.0 / 2.4)) - 0.055;
    return select(hi, lo, cutoff);
}

// Mirrors mikui_color::srgb_to_linear (crates/color/src/srgb.rs); pinned by `wgsl_transfer_copies_match_mikui_color` and `wgsl_transfer_copies_agree_with_mikui_color_on_the_gpu` (crates/graphics/src/render/colour_transfer_pin.rs).
fn srgb_to_linear(c: vec3<f32>) -> vec3<f32> {
    let cutoff = c <= vec3<f32>(0.04045);
    let lo = c / 12.92;
    let hi = pow((c + 0.055) / 1.055, vec3<f32>(2.4));
    return select(hi, lo, cutoff);
}

@fragment
fn fs_present(in: VsOut) -> @location(0) vec4<f32> {
    let c = textureSample(src_tex, src_sampler, in.uv);
    if (flags.encode_srgb == 0u && (flags.transparent == 0u || c.a == 1.0)) {
        return c;
    }
    if (c.a == 0.0) {
        return vec4<f32>(0.0);
    }
    let encoded = linear_to_srgb(c.rgb / c.a) * c.a;
    if (flags.encode_srgb == 1u) {
        return vec4<f32>(encoded, c.a);
    }
    return vec4<f32>(srgb_to_linear(encoded), c.a);
}
