// `Primitive::Scrim`: a separable Gaussian over what is already painted, then a
// translucent colour over it, both on sRGB-encoded values as CSS does.
//
// `fs_scrim_horizontal` reads the live target one texel at a time, so that a
// linear-light target can be encoded before anything is averaged, and writes
// premultiplied encoded values to an 8-bit UNORM scratch. `fs_scrim_composite`
// blurs that scratch vertically (encoded values filter correctly, so two
// texels share one bilinear fetch), composites the colour and writes back in
// the target's own storage. Both clamp to the scrim's own pixels.

struct ScrimParams {
    // The CSS colour: straight sRGB-encoded rgb, and alpha.
    color: vec4<f32>,
    // First texel (x, y) and last texel (z, w) of the scrim.
    bounds: vec4<f32>,
    // Gaussian standard deviation in device pixels, per axis.
    sigma: vec2<f32>,
    // 1 when the target holds linear-light values, 0 when it holds encoded.
    linear_target: u32,
    // 1 when the target's alpha carries the colour: whatever shows the target
    // lays it over an opaque `color` and so mixes the two itself.
    in_alpha: u32,
};

@group(0) @binding(0) var src_tex: texture_2d<f32>;
@group(0) @binding(1) var src_sampler: sampler;
@group(0) @binding(2) var<uniform> params: ScrimParams;

@vertex
fn vs_scrim(@builtin(vertex_index) vi: u32) -> @builtin(position) vec4<f32> {
    var clip = array<vec2<f32>, 3>(
        vec2<f32>(-1.0, -1.0),
        vec2<f32>( 3.0, -1.0),
        vec2<f32>(-1.0,  3.0),
    );
    return vec4<f32>(clip[vi], 0.0, 1.0);
}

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

// Three standard deviations, rounded up to an even count so that the vertical
// pass can take the texels in pairs.
fn radius(sigma: f32) -> i32 {
    if (sigma < 0.25) {
        return 0;
    }
    let r = i32(min(ceil(3.0 * sigma), 256.0));
    return r + (r & 1);
}

fn weight(offset: f32, sigma: f32) -> f32 {
    let x = offset / sigma;
    return exp(-0.5 * x * x);
}

// One target texel as premultiplied sRGB-encoded values. A target stores
// premultiplied values; the transfer applies to the straight colour.
fn encoded_texel(p: vec2<i32>) -> vec4<f32> {
    let c = textureLoad(src_tex, p, 0);
    if (params.linear_target == 0u) {
        return c;
    }
    if (c.a <= 0.0) {
        return vec4<f32>(0.0);
    }
    let straight = clamp(c.rgb / c.a, vec3<f32>(0.0), vec3<f32>(1.0));
    return vec4<f32>(linear_to_srgb(straight) * c.a, c.a);
}

@fragment
fn fs_scrim_horizontal(@builtin(position) pos: vec4<f32>) -> @location(0) vec4<f32> {
    let p = vec2<i32>(pos.xy);
    let first = i32(params.bounds.x);
    let last = i32(params.bounds.z);
    let r = radius(params.sigma.x);
    var sum = encoded_texel(p);
    var total = 1.0;
    for (var i = 1; i <= r; i += 1) {
        let w = weight(f32(i), params.sigma.x);
        sum += (encoded_texel(vec2<i32>(max(p.x - i, first), p.y))
            + encoded_texel(vec2<i32>(min(p.x + i, last), p.y))) * w;
        total += 2.0 * w;
    }
    return sum / total;
}

@fragment
fn fs_scrim_composite(@builtin(position) pos: vec4<f32>) -> @location(0) vec4<f32> {
    let size = vec2<f32>(textureDimensions(src_tex));
    let first = params.bounds.y + 0.5;
    let last = params.bounds.w + 0.5;
    let r = radius(params.sigma.y);
    var sum = textureSampleLevel(src_tex, src_sampler, pos.xy / size, 0.0);
    var total = 1.0;
    for (var i = 1; i < r; i += 2) {
        let near = weight(f32(i), params.sigma.y);
        let far = weight(f32(i + 1), params.sigma.y);
        let w = near + far;
        let offset = f32(i) + far / w;
        let above = vec2<f32>(pos.x, max(pos.y - offset, first)) / size;
        let below = vec2<f32>(pos.x, min(pos.y + offset, last)) / size;
        sum += (textureSampleLevel(src_tex, src_sampler, above, 0.0)
            + textureSampleLevel(src_tex, src_sampler, below, 0.0)) * w;
        total += 2.0 * w;
    }
    let blurred = sum / total;

    let cover = params.color.a;
    if (params.in_alpha == 1u) {
        // What stays of the page is its share of the mix.
        if (blurred.a <= 0.0) {
            return vec4<f32>(0.0);
        }
        let page = clamp(blurred.rgb / blurred.a, vec3<f32>(0.0), vec3<f32>(1.0));
        let share = blurred.a * (1.0 - cover);
        if (params.linear_target == 0u) {
            return vec4<f32>(page * share, share);
        }
        return vec4<f32>(srgb_to_linear(page) * share, share);
    }
    let alpha = cover + blurred.a * (1.0 - cover);
    if (alpha <= 0.0) {
        return vec4<f32>(0.0);
    }
    let premultiplied = params.color.rgb * cover + blurred.rgb * (1.0 - cover);
    let straight = clamp(premultiplied / alpha, vec3<f32>(0.0), vec3<f32>(1.0));
    if (params.linear_target == 0u) {
        return vec4<f32>(straight * alpha, alpha);
    }
    return vec4<f32>(srgb_to_linear(straight) * alpha, alpha);
}
