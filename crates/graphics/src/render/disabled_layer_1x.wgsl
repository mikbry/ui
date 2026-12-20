// Offscreen-layer "group opacity" composite for a disabled widget's own
// chrome (#533): the structural fix issue #533's own "Corrected model"
// section proposes, instead of patching each layer's dimming formula
// against a CPU-predicted backdrop one at a time — render the widget's real
// *enabled*-looking chrome to an offscreen layer, then composite that whole
// already-rendered layer over its real backdrop at shadcn's
// `disabled:opacity-50` group opacity, exactly what CSS `opacity: 0.5` does
// to an element's own (opaque) subtree.
//
// This is the no-MSAA half of that compositor (#533 review round 6):
// `disabled_layer_msaa.wgsl` is the other half, a *separate* WGSL module
// containing every entry point that declares `@builtin(sample_index)`. They
// used to be one file; splitting them is the fix for a real startup bug —
// see that file's own top doc for the why. The two files duplicate a few
// small helpers (`linear_to_srgb`/`srgb_to_linear`, `vs_fullscreen`) rather
// than sharing them, matching this crate's existing convention of each
// shader file carrying its own copy of anything it needs (no WGSL
// `#include` mechanism this build has) — see e.g. `ui_triangles.wgsl`/
// `present.wgsl`/`backdrop.wgsl` each already doing the same for their own
// linear/sRGB conversions. `composite_sample` below, by contrast, is *not*
// duplicated into `disabled_layer_msaa.wgsl` (#533 review round 8): that
// file's own `fs_composite_msaa` needs a materially different computation,
// not just this same one run per sample — see its own doc for why.
//
// `layer_tex` holds whatever the ordinary UI pipeline's own straight-alpha
// blend (`ui_triangles.wgsl`'s `ALPHA_BLENDING` target) naturally leaves
// behind once drawn onto a transparent (0,0,0,0)-cleared scratch target:
// linear-light, alpha-*premultiplied* color (`rgb = straight_rgb * a`) —
// the enabled-appearance calculation uses that representation directly.
//
// `backdrop_tex` is a snapshot of whatever was already painted into the
// live target before this ran (copied, never sampled live — see
// `render::disabled_layer::DisabledLayerCompositor::composite`'s own doc
// for why) — the SAME linear intermediate format/space every other lane
// here composites in (ADR 0006), so no space conversion is needed on read
// either.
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

struct LayerParams {
    x: u32,
    y: u32,
    opacity: f32,
    padding: f32,
};

@group(0) @binding(5) var<uniform> params: LayerParams;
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

fn composite_sample(layer: vec4<f32>, backdrop: vec4<f32>, opacity: f32) -> vec4<f32> {
    if (opacity == 0.0) {
        return backdrop;
    }
    if (backdrop.a == 0.0) {
        return layer * opacity;
    }

    // Interpolate the backdrop and the enabled appearance in premultiplied
    // sRGB, then decode the resulting straight color. Each endpoint contributes
    // in proportion to its alpha. With an opaque backdrop the weight is opacity.
    let enabled_rgb = layer.rgb + backdrop.rgb * (1.0 - layer.a);
    if (backdrop.a == 1.0) {
        let mixed_srgb = mix(linear_to_srgb(backdrop.rgb), linear_to_srgb(enabled_rgb), opacity);
        return vec4<f32>(srgb_to_linear(mixed_srgb), 1.0);
    }

    let enabled_alpha = backdrop.a + layer.a * (1.0 - backdrop.a);
    let alpha = backdrop.a + (layer.a * opacity) * (1.0 - backdrop.a);
    let keep = (backdrop.a / enabled_alpha) * (1.0 - opacity);
    let mixed_srgb = (
        linear_to_srgb(backdrop.rgb / backdrop.a) * keep
        + linear_to_srgb(enabled_rgb / enabled_alpha) * opacity
    ) / (keep + opacity);
    return vec4<f32>(min(srgb_to_linear(mixed_srgb), vec3<f32>(1.0)) * alpha, alpha);
}

// No-MSAA path (`DisabledLayerCompositor`'s own `sample_count == 1`):
// `layer_tex` is the single resolved sample there already is, read with the
// filtering sampler exactly like `backdrop_tex`.
@fragment
fn fs_composite_1x(in: FullscreenVsOut) -> @location(0) vec4<f32> {
    let layer = textureSample(layer_tex, tex_sampler, in.uv);
    if (layer.a <= 0.0) {
        discard;
    }
    let backdrop = textureSample(backdrop_tex, tex_sampler, in.uv);
    return composite_sample(layer, backdrop, params.opacity);
}

// The encoded layer and embedded target already share the CSS blend space.
// Scaling all premultiplied channels applies group opacity in one blend.
@fragment
fn fs_composite_encoded(in: FullscreenVsOut) -> @location(0) vec4<f32> {
    return textureLoad(layer_tex, vec2<i32>(in.pos.xy), 0) * params.opacity;
}
