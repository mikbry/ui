// Offscreen-layer "group opacity" composite for a disabled widget's own
// chrome (#533): the structural fix issue #533's own "Corrected model"
// section proposes, instead of patching each layer's dimming formula
// against a CPU-predicted backdrop one at a time — render the widget's real
// *enabled*-looking chrome to an offscreen layer, then composite that whole
// already-rendered layer over its real backdrop at shadcn's
// `disabled:opacity-50` group opacity, exactly what CSS `opacity: 0.5` does
// to an element's own (opaque) subtree.
//
// `layer_tex` holds whatever the ordinary UI pipeline's own straight-alpha
// blend (`ui_triangles.wgsl`'s `ALPHA_BLENDING` target) naturally leaves
// behind once drawn onto a transparent (0,0,0,0)-cleared scratch target:
// linear-light, alpha-*premultiplied* color (`rgb = straight_rgb * a`) —
// this shader relies on exactly that shape and never un-premultiplies it,
// since the first step below needs it premultiplied.
//
// `backdrop_tex` is a snapshot of whatever was already painted into the
// live target before this ran (copied, not sampled live — see
// `render::disabled_layer::DisabledLayerCompositor::composite`'s own doc for
// why) — the SAME linear intermediate format/space every other lane here
// composites in (ADR 0006), so no space conversion is needed on read either.
//
// Two distinct steps, two distinct spaces — mirrors
// `components::button::disabled_dim`'s own two-space model exactly,
// generalized from one flat color to a per-pixel textured layer:
//
// 1. `enabled`: the real "if this widget were enabled" appearance — the
//    already-rendered (premultiplied) layer composited over the real
//    backdrop, in LINEAR light. This is this renderer's own real cross-draw
//    blend space (ADR 0006, every native mode) — the space the GPU's own
//    fixed-function blend would actually use if this draw call weren't
//    disabled.
// 2. The final 50% group-opacity lerp — `enabled` toward `backdrop` — is a
//    document-level CSS semantic (`opacity: 0.5`'s own alpha compositing),
//    not an internal GPU rendering detail, and CSS alpha compositing is
//    always direct sRGB, regardless of what pipeline produced the colors
//    feeding into it (see `disabled_dim`'s own doc for the full argument).
//
// Written with blending disabled (`blend: None` on the pipeline) — this
// fragment fully determines the output pixel, so it must *replace* the
// destination, never blend over it, matching `backdrop.wgsl`'s own
// `fs_composite` convention.

struct FullscreenVsOut {
    @builtin(position) pos: vec4<f32>,
    @location(0) uv: vec2<f32>,
};

@group(0) @binding(0) var layer_tex: texture_2d<f32>;
@group(0) @binding(1) var backdrop_tex: texture_2d<f32>;
@group(0) @binding(2) var tex_sampler: sampler;

// Oversized full-screen triangle, identical to `backdrop.wgsl`'s/
// `present.wgsl`'s own `vs_fullscreen`/`vs_present` — the composite draw's
// own scissor rect (set by the caller) restricts which pixels this actually
// touches.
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

@fragment
fn fs_composite(in: FullscreenVsOut) -> @location(0) vec4<f32> {
    let layer = textureSample(layer_tex, tex_sampler, in.uv);

    // #533 review (round 2): this draw's own geometry is one oversized
    // fullscreen triangle, scissored only to the *bounding* rect of the
    // widget's `rect` — a rounded-corner widget leaves real pixels inside
    // that rect, at its corners, where the layer was never touched
    // (`layer.a == 0.0`, still exactly the `TRANSPARENT` clear color no
    // draw overwrote). Falling through below would still *replace* the
    // live attachment there with `backdrop_lin`'s own resolved value —
    // numerically a no-op value-wise (`enabled_lin` reduces to
    // `backdrop_lin` when `layer.a == 0.0`, so `mixed_srgb` lands back on
    // plain `backdrop_lin`), but this pipeline's `multisample.count` can
    // be > 1 (matches the live MSAA attachment — see
    // `DisabledLayerCompositor::layer_msaa_view`'s own doc), and a replace
    // write broadcasts that ONE resolved-average value into *every* sample
    // at the pixel, uniformly — discarding whatever per-sample variance an
    // earlier antialiased edge at that exact pixel (another widget's own
    // rounded corner, a card's border, anything occupying the same screen
    // pixel as this bounding-box corner) had left behind. A later draw
    // that blends against only *some* of those samples then computes a
    // wrong result, because the samples it reads no longer hold what was
    // really there. `discard` instead leaves every sample at a
    // zero-coverage pixel exactly as this pass's own `LoadOp::Load`
    // found it — a true per-sample no-op, not just an average-preserving
    // one. See `disabled_layer.rs`'s own
    // `composite_preserves_msaa_samples_at_zero_layer_coverage` for the
    // regression this pins.
    if (layer.a <= 0.0) {
        discard;
    }

    let backdrop_lin = textureSample(backdrop_tex, tex_sampler, in.uv).rgb;

    // Step 1: the real "if this were enabled" appearance — the already-
    // premultiplied layer over the real backdrop, in linear light.
    let enabled_lin = layer.rgb + backdrop_lin * (1.0 - layer.a);

    // Step 2: the CSS `opacity: 0.5` group-opacity lerp, always direct sRGB.
    let mixed_srgb = mix(linear_to_srgb(backdrop_lin), linear_to_srgb(enabled_lin), 0.5);

    return vec4<f32>(srgb_to_linear(mixed_srgb), 1.0);
}
