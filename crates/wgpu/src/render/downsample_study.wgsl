// Test-only #250 candidate, appended to the shipped backdrop shader so that
// weights, geometry, clip and premultiplied tint use the same definitions.
// For even dimensions one bilinear lookup is an exact 2x2 box reduction.
// Odd extents use normalized full-frame mapping with ceil(size/2) samples.
@fragment
fn fs_reduce(in: FullscreenVsOut) -> @location(0) vec4<f32> {
    return textureSample(src_tex, src_sampler, in.uv);
}

@fragment
fn fs_blur_v_low(in: FullscreenVsOut) -> @location(0) vec4<f32> {
    var sum = vec4<f32>(0.0);
    var wsum = 0.0;
    for (var i = -TAPS; i <= TAPS; i = i + 1) {
        let fi = f32(i);
        let w = gaussian_tap(fi, blur.sigma);
        let offset = vec2<f32>(0.0, blur.texel.y * fi * blur.step);
        sum += textureSample(src_tex, src_sampler, in.uv + offset) * w;
        wsum += w;
    }
    return sum / max(wsum, 0.0001);
}

@fragment
fn fs_reconstruct(in: CompositeVsOut) -> @location(0) vec4<f32> {
    let blurred = textureSample(blur_h_tex, blur_h_sampler, in.uv);
    let tint = composite.tint;
    let result = vec4<f32>(tint.rgb * tint.a + blurred.rgb * (1.0 - tint.a),
                          tint.a + blurred.a * (1.0 - tint.a));
    if (clip_mask_excludes(in.pos.xy)) {
        discard;
    }
    return result;
}
