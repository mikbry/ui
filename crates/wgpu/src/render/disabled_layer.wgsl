// Offscreen-layer "group opacity" composite for a disabled control's own
// chrome (#558 vibrancy review round 8): render the control's real
// *enabled*-looking chrome (fill/stroke/label — or fill/stroke/text for a
// `TextField`) into an offscreen layer first, then composite that whole
// already-rendered layer over its real backdrop at the CSS `opacity`
// group-opacity factor, exactly what CSS `opacity: k` does to an element's
// own (opaque) subtree — the fix the round-8 review's own design hint
// proposes, instead of baking a dimmed color into each overlapping
// primitive independently (which compounds coverage wherever two of them
// overlap, and double-counts the real backdrop whenever that backdrop is
// itself translucent, e.g. a vibrant window).
//
// `layer_tex` holds whatever the ordinary UI pipeline's own straight-alpha
// blend (`ui_triangles.wgsl`'s `ALPHA_BLENDING` target) naturally leaves
// behind once the layer's own children draw onto a transparent
// (0,0,0,0)-cleared scratch target: linear-light, alpha-*premultiplied*
// color (`rgb = straight_rgb * a`) — this is the group's own self-contained
// rendered appearance, exactly CSS's "render the subtree as its own image"
// step; it was never composited over anything, so its alpha is the group's
// real own coverage, not forced to `1.0`.
//
// `backdrop_tex` is a snapshot of whatever was already painted into the
// live target before this ran (copied, not sampled live — see
// `render::disabled_layer::DisabledLayerCompositor::composite`'s own doc
// for why), in the SAME linear intermediate format/space every other lane
// here composites in (ADR 0006) — and, unlike #533's own earlier
// `disabled_layer.wgsl` draft, read with its REAL alpha, never assumed
// opaque: a vibrant window's real backdrop can be genuinely translucent,
// and discarding that alpha here would double-count it the same way the
// per-primitive `disabled_dim` bake once did (#558 review round 7).
//
// Three distinct steps, mirroring `components::button::disabled_dim`'s own
// two-space model exactly, generalized from one flat color to a per-pixel
// textured layer:
//
// 1. The group's own enabled-looking appearance (`layer_tex`) — already
//    computed by the GPU's own native cross-draw blend while the layer's
//    children rendered (ADR 0006, this renderer's own linear-light
//    pipeline) — needs no further work here.
// 2. CSS `opacity: k` *scales* that already-rendered result's own alpha by
//    `k` — it does not replace that alpha with `k` outright (#558 review
//    round 7's own finding, generalized here: the same mistake would
//    silently reappear in a textured layer if this step picked `dimmed.a =
//    params.opacity` instead of `layer.a * params.opacity`). Scaling a
//    premultiplied color by a scalar is exactly equivalent to
//    "unpremultiply, scale alpha by k, re-premultiply" (linearity of
//    premultiplication under a scalar), so this step is just a flat
//    multiply of every channel, including alpha, by `params.opacity`.
// 3. The final composite of that scaled-down layer over the real backdrop
//    is a document-level CSS semantic (`opacity`'s own alpha compositing),
//    not an internal GPU rendering detail, and CSS alpha compositing is
//    always direct sRGB, on every target, regardless of what pipeline
//    produced the colors feeding into it (same #506 review round 10
//    contract `disabled_dim`'s own final lerp is pinned to) — so both
//    `layer_tex` and `backdrop_tex` are unpremultiplied and converted from
//    this renderer's native linear light to sRGB-encoded straight color
//    before this step's lerp, and the lerp's result is converted back to
//    linear-premultiplied for storage, since every other lane here still
//    composites in the native linear intermediate (ADR 0006).
//
// Written with blending disabled (`blend: None` on the pipeline) — this
// fragment fully determines the output pixel (it already carries the real
// backdrop's own contribution via `backdrop_tex`), so it must *replace*
// the destination, never blend over it, matching `backdrop.wgsl`'s own
// `fs_composite` convention.

struct FullscreenVsOut {
    @builtin(position) pos: vec4<f32>,
    @location(0) uv: vec2<f32>,
};

@group(0) @binding(0) var layer_tex: texture_2d<f32>;
@group(0) @binding(1) var backdrop_tex: texture_2d<f32>;
@group(0) @binding(2) var tex_sampler: sampler;

struct LayerParams {
    // CSS group-opacity factor (e.g. `DISABLED_CSS_ALPHA_FACTOR`, 0.5).
    opacity: f32,
    // Three scalar `f32` paddings, not a `vec3<f32>`: a `vec3<f32>` member
    // has a 16-byte WGSL alignment, which would push this field to offset
    // 16 and the struct to 32 bytes — mismatching the Rust-side
    // `LayerParams`'s 16-byte, 4-byte-aligned `[f32; 3]` padding exactly
    // (confirmed by CI's `gpu-offscreen` job: "buffer... bound with size
    // 16 where the shader expects 32"). Scalar `f32`s are 4-byte aligned,
    // so they pack contiguously right after `opacity`.
    _pad0: f32,
    _pad1: f32,
    _pad2: f32,
};

@group(0) @binding(3) var<uniform> params: LayerParams;

// Oversized full-screen triangle, identical to `backdrop.wgsl`'s/
// `present.wgsl`'s own `vs_fullscreen`/`vs_present` — the composite draw's
// own scissor rect (set by the caller) restricts which pixels this
// actually touches; the layer's own per-pixel alpha (zero everywhere
// outside the control's real footprint) makes this a no-op past that
// anyway, so the scissor is an optimization, not a correctness
// requirement.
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

// linear <-> sRGB, matching `types::linear_to_srgb`/`types::srgb_to_linear`
// component-wise (`ui_triangles.wgsl`/`present.wgsl`/`backdrop.wgsl` each
// carry their own identical copy rather than a shared WGSL include, which
// this crate's build has no mechanism for).
fn linear_to_srgb(c: vec3<f32>) -> vec3<f32> {
    let cutoff = c <= vec3<f32>(0.0031308);
    let lo = c * 12.92;
    let hi = 1.055 * pow(c, vec3<f32>(1.0 / 2.4)) - 0.055;
    return select(hi, lo, cutoff);
}

fn srgb_to_linear(c: vec3<f32>) -> vec3<f32> {
    let cutoff = c <= vec3<f32>(0.04045);
    let lo = c / 12.92;
    let hi = pow((c + 0.055) / 1.055, vec3<f32>(2.4));
    return select(hi, lo, cutoff);
}

// Same `ClipMask` shape/helpers as `backdrop.wgsl`'s own copy (#511) —
// duplicated rather than shared (no WGSL cross-module include). A rounded
// `ScrollArea` clip active when `Scene::push_layer` was pushed narrows the
// composite draw's own footprint the same way it narrows every other
// lane's.
struct ClipMaskEntry {
    center: vec2<f32>,
    half_size: vec2<f32>,
    radii: vec4<f32>,
};

struct ClipMask {
    len: u32,
    dpr_x: f32,
    dpr_y: f32,
    pad0: u32,
    entries: array<ClipMaskEntry>,
};

@group(1) @binding(0) var<storage, read> clip_mask: ClipMask;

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
fn fs_composite(in: FullscreenVsOut) -> @location(0) vec4<f32> {
    let layer = textureSample(layer_tex, tex_sampler, in.uv);
    let dst = textureSample(backdrop_tex, tex_sampler, in.uv);

    // Step 2: scale the group's own already-rendered premultiplied color
    // by the opacity factor — see this file's own doc point 2.
    let dimmed = layer * params.opacity;

    // Step 3: composite `dimmed` over `dst`, always direct sRGB (doc point
    // 3 above) — unpremultiply both from native linear light to straight,
    // convert to sRGB-encoded straight, lerp there, then convert back to
    // linear-premultiplied for storage.
    let dimmed_straight_lin = select(vec3<f32>(0.0), dimmed.rgb / dimmed.a, vec3<bool>(dimmed.a > 0.0));
    let dst_straight_lin = select(vec3<f32>(0.0), dst.rgb / dst.a, vec3<bool>(dst.a > 0.0));
    let dimmed_straight_srgb = linear_to_srgb(dimmed_straight_lin);
    let dst_straight_srgb = linear_to_srgb(dst_straight_lin);

    let out_a = dimmed.a + dst.a * (1.0 - dimmed.a);
    let out_straight_srgb = select(
        vec3<f32>(0.0),
        (dimmed_straight_srgb * dimmed.a + dst_straight_srgb * dst.a * (1.0 - dimmed.a)) / out_a,
        vec3<bool>(out_a > 0.0),
    );
    let out_straight_lin = srgb_to_linear(out_straight_srgb);
    let out_premult_lin = out_straight_lin * out_a;

    // Every invocation runs the sampling/math above identically — the
    // mask test (and its `discard`) comes last, so this never puts it
    // inside fragment-data-dependent control flow (naga's uniformity
    // analysis), same discipline as `backdrop.wgsl`'s own `fs_composite`.
    if (clip_mask_excludes(in.pos.xy)) {
        discard;
    }
    return vec4<f32>(out_premult_lin, out_a);
}
