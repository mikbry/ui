// Real backdrop blur (#187): two passes that sample whatever has already
// been painted into the target up to this point in scene order — never a
// static texture.
//
// Pass 1 (`fs_blur_h`) reads the live target and writes a horizontally
// blurred copy into a same-size scratch texture, via the oversized
// full-screen triangle trick `present.wgsl` already uses.
//
// Pass 2 (`fs_composite`) reads that scratch texture with *vertical* taps
// (completing the separable Gaussian) and mixes `tint` over the result,
// but only across the rounded-rect polygon `vs_composite`'s vertex buffer
// describes (built on the CPU from the same corner-arc boundary
// `tessellation::rounded_rect_boundary` uses for `Quad`) — pixels outside
// that polygon are never touched by this draw, so the panel's rounded
// corners come from real geometry, not a shader-side distance mask, exactly
// like every other rounded `Quad` in this renderer.
//
// Both passes write with blending disabled: the fragment itself computes
// the final color from the blurred sample (and, in pass 2, the tint mix),
// so this draw must *replace* the destination pixel, not blend over the
// sharp backdrop still sitting there from before this primitive ran.

const TAPS: i32 = 4; // 2*TAPS+1 = 9 taps per axis.

struct BlurParams {
    texel: vec2<f32>,
    sigma: f32,
    step: f32,
};

@group(0) @binding(0) var src_tex: texture_2d<f32>;
@group(0) @binding(1) var src_sampler: sampler;
@group(0) @binding(2) var<uniform> blur: BlurParams;

struct FullscreenVsOut {
    @builtin(position) pos: vec4<f32>,
    @location(0) uv: vec2<f32>,
};

// Oversized full-screen triangle, identical to `present.wgsl`'s `vs_present`.
@vertex
fn vs_fullscreen(@builtin(vertex_index) vi: u32) -> FullscreenVsOut {
    var clip = array<vec2<f32>, 3>(
        vec2<f32>(-1.0, -1.0),
        vec2<f32>( 3.0, -1.0),
        vec2<f32>(-1.0,  3.0),
    );
    let p = clip[vi];
    var out: FullscreenVsOut;
    out.pos = vec4<f32>(p, 0.0, 1.0);
    out.uv = vec2<f32>(p.x * 0.5 + 0.5, 0.5 - p.y * 0.5);
    return out;
}

fn gaussian_tap(fi: f32, sigma: f32) -> f32 {
    let s = max(sigma, 0.0001);
    return exp(-0.5 * (fi * fi) / (s * s));
}

@fragment
fn fs_blur_h(in: FullscreenVsOut) -> @location(0) vec4<f32> {
    var sum = vec4<f32>(0.0);
    var wsum = 0.0;
    for (var i = -TAPS; i <= TAPS; i = i + 1) {
        let fi = f32(i);
        let w = gaussian_tap(fi, blur.sigma);
        let offset = vec2<f32>(blur.texel.x * fi * blur.step, 0.0);
        sum += textureSample(src_tex, src_sampler, in.uv + offset) * w;
        wsum += w;
    }
    return sum / max(wsum, 0.0001);
}

struct CompositeVertexInput {
    @location(0) position: vec3<f32>,
    @location(1) uv: vec2<f32>,
};

struct CompositeVsOut {
    @builtin(position) pos: vec4<f32>,
    @location(0) uv: vec2<f32>,
};

@vertex
fn vs_composite(input: CompositeVertexInput) -> CompositeVsOut {
    var out: CompositeVsOut;
    out.pos = vec4<f32>(input.position, 1.0);
    out.uv = input.uv;
    return out;
}

struct CompositeParams {
    texel: vec2<f32>,
    sigma: f32,
    step: f32,
    tint: vec4<f32>,
};

@group(0) @binding(0) var blur_h_tex: texture_2d<f32>;
@group(0) @binding(1) var blur_h_sampler: sampler;
@group(0) @binding(2) var<uniform> composite: CompositeParams;

// #511: a `ScrollArea`'s rounded content clip, applied to this pass too —
// a `Backdrop` panel scrolled near a rounded corner must stop at the same
// boundary every other primitive inside the `ScrollArea` now does. Only
// `fs_composite` reads this (`fs_blur_h`, pass 1, blurs the *unclipped*
// frame — the clip only ever narrows what pass 2 is allowed to draw, same
// as the plain rectangular scissor `composite`'s own caller already
// applies via `set_scissor_rect`), so `fs_blur_h`'s pipeline keeps its
// original single-bind-group layout unchanged; only the composite
// pipeline's layout adds this second group.
//
// Unlike `ui_triangles.wgsl`'s analytic coverage ramp, this is a **hard
// discard**, not an anti-aliased blend: this pass's own `blend: None`
// state means a fragment's output *replaces* whatever pixel already sits
// in `draw_target` rather than compositing over it (see this file's own
// "Why two passes" module doc) — a fractional-alpha output here would
// write a half-transparent pixel over the real content underneath
// instead of leaving it untouched, which `discard` (skip the fragment
// entirely) does correctly and a coverage multiply would not.
struct ClipMaskEntry {
    center: vec2<f32>,
    half_size: vec2<f32>,
    radii: vec4<f32>,
};

// #511 second review round: see `ui_triangles.wgsl`'s matching `ClipMask`
// for why this is a storage buffer with a `len`/`dpr_x`/`dpr_y` header
// ahead of a runtime-sized `entries` tail (no fixed cap), rather than a
// fixed-capacity uniform buffer.
struct ClipMask {
    len: u32,
    dpr_x: f32,
    dpr_y: f32,
    pad0: u32,
    entries: array<ClipMaskEntry>,
};

@group(1) @binding(0) var<storage, read> clip_mask: ClipMask;

// Same independent-per-corner rounded-rect SDF as `ui_triangles.wgsl`'s
// `rounded_box_sdf_corners` — duplicated rather than shared (no WGSL
// cross-module include), see that function's own doc for the formula.
fn clip_mask_corner_radius_for(p: vec2<f32>, radii: vec4<f32>) -> f32 {
    let top = select(radii.x, radii.y, p.x > 0.0);
    let bottom = select(radii.w, radii.z, p.x > 0.0);
    return select(top, bottom, p.y > 0.0);
}

fn clip_mask_sdf(p: vec2<f32>, half_size: vec2<f32>, radii: vec4<f32>) -> f32 {
    let r = clamp(clip_mask_corner_radius_for(p, radii), 0.0, min(half_size.x, half_size.y));
    let d = abs(p) - half_size + vec2<f32>(r, r);
    return length(max(d, vec2<f32>(0.0, 0.0))) - r + min(max(d.x, d.y), 0.0);
}

// `true` iff `frag_pos` (physical pixels, `@builtin(position).xy`'s own
// space) sits outside *any* active rounded-clip entry — see
// `ui_triangles.wgsl`'s `clip_mask_coverage` for the same `max`-over-
// entries intersection test, here resolved to a boolean for `discard`
// instead of a coverage ramp.
fn clip_mask_excludes(frag_pos: vec2<f32>) -> bool {
    if (clip_mask.len == 0u) {
        return false;
    }
    let p = frag_pos / vec2<f32>(clip_mask.dpr_x, clip_mask.dpr_y);
    var max_d = -1e9;
    for (var i = 0u; i < clip_mask.len; i = i + 1u) {
        let e = clip_mask.entries[i];
        let d = clip_mask_sdf(p - e.center, e.half_size, e.radii);
        max_d = max(max_d, d);
    }
    return max_d > 0.0;
}

@fragment
fn fs_composite(in: CompositeVsOut) -> @location(0) vec4<f32> {
    var sum = vec4<f32>(0.0);
    var wsum = 0.0;
    for (var i = -TAPS; i <= TAPS; i = i + 1) {
        let fi = f32(i);
        let w = gaussian_tap(fi, composite.sigma);
        let offset = vec2<f32>(0.0, composite.texel.y * fi * composite.step);
        sum += textureSample(blur_h_tex, blur_h_sampler, in.uv + offset) * w;
        wsum += w;
    }
    let blurred = sum / max(wsum, 0.0001);
    let tint = composite.tint;
    // Premultiplied "over", not a plain `mix` (#558 vibrancy review round
    // 4): `blurred` is itself premultiplied (a linear weighted average of
    // the shared intermediate's own premultiplied samples stays
    // premultiplied), and this `blend: None` pass has no GPU blend
    // equation to composite it for us — the fragment's own return value
    // *is* the final stored pixel. The old `vec4(mix(blurred.rgb,
    // tint.rgb, tint.a), 1.0)` only ever matched this formula when
    // `blurred.a` was already `1.0` (true for every pre-#558 opaque
    // window, and still true algebraically below), but forcing alpha to
    // `1.0` unconditionally made a translucent-tint backdrop panel fully
    // opaque instead of translucent to whatever real desktop sits behind
    // a vibrant window. At `blurred.a == 1.0` this reduces to exactly the
    // old formula: `out_rgb = tint.rgb*tint.a + blurred.rgb*(1-tint.a)`
    // is `mix(blurred.rgb, tint.rgb, tint.a)`, and
    // `out_a = tint.a + 1.0*(1-tint.a) = 1.0`.
    let out_rgb = tint.rgb * tint.a + blurred.rgb * (1.0 - tint.a);
    let out_a = tint.a + blurred.a * (1.0 - tint.a);
    // Every invocation runs the sampling loop above identically — the
    // mask test (and its `discard`) comes last, after every derivative-
    // sensitive `textureSample` call, so this never puts one inside
    // fragment-data-dependent control flow (naga's uniformity analysis).
    if (clip_mask_excludes(in.pos.xy)) {
        discard;
    }
    return vec4<f32>(out_rgb, out_a);
}
