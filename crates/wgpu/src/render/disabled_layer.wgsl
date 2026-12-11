// Offscreen-layer "group opacity" composite for a disabled widget's own
// chrome (#533): the structural fix issue #533's own "Corrected model"
// section proposes, instead of patching each layer's dimming formula
// against a CPU-predicted backdrop one at a time — render the widget's real
// *enabled*-looking chrome to an offscreen layer, then composite that whole
// already-rendered layer over its real backdrop at shadcn's
// `disabled:opacity-50` group opacity, exactly what CSS `opacity: 0.5` does
// to an element's own (opaque) subtree.
//
// `layer_tex`/`layer_tex_ms` hold whatever the ordinary UI pipeline's own
// straight-alpha blend (`ui_triangles.wgsl`'s `ALPHA_BLENDING` target)
// naturally leaves behind once drawn onto a transparent (0,0,0,0)-cleared
// scratch target: linear-light, alpha-*premultiplied* color
// (`rgb = straight_rgb * a`) — this shader relies on exactly that shape and
// never un-premultiplies it, since the first step below needs it
// premultiplied.
//
// `backdrop_tex` is a snapshot of whatever was already painted into the
// live target before this ran (copied, not sampled live — see
// `render::disabled_layer::DisabledLayerCompositor::composite`'s own doc for
// why) — the SAME linear intermediate format/space every other lane here
// composites in (ADR 0006), so no space conversion is needed on read either.
// It is always the *resolved* (single-sample) snapshot, even under MSAA
// (#533 review round 4's own "Backdrop stays resolved under MSAA" heading in
// the PR body records why that residual gap is accepted rather than fixed
// here).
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

// #533 review round 4: the *raw*, still-multisampled layer attachment —
// bound only by `fs_composite_msaa` (never `fs_composite_1x`, and never at
// the same time: `DisabledLayerCompositor::new` builds exactly one of the
// two pipelines, picked once from its own fixed `sample_count`, never both).
// Reading this directly via `textureLoad` (no sampler — multisampled
// textures can't be sampled, only loaded) is what makes `fs_composite_msaa`
// correct where round 3's resolved-and-rounded approach was not: see that
// function's own doc for the full "why".
@group(0) @binding(3) var layer_tex_ms: texture_multisampled_2d<f32>;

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

// The shared group-opacity math both entry points below apply to whatever
// single premultiplied layer sample they were each handed — `fs_composite_1x`
// passes the whole resolved pixel, `fs_composite_msaa` passes one real,
// untouched MSAA sample. Identical formula either way: round 2's fix
// (#533 review round 2), unchanged since.
fn composite_sample(layer: vec4<f32>, backdrop_lin: vec3<f32>) -> vec4<f32> {
    let enabled_lin = layer.rgb + backdrop_lin * (1.0 - layer.a);
    let mixed_srgb = mix(linear_to_srgb(backdrop_lin), linear_to_srgb(enabled_lin), 0.5);
    return vec4<f32>(srgb_to_linear(mixed_srgb), 1.0);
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
    let backdrop_lin = textureSample(backdrop_tex, tex_sampler, in.uv).rgb;
    return composite_sample(layer, backdrop_lin);
}

// MSAA path (#533 review round 4, replacing round 3's broken attempt at the
// same problem — see the PR body's "Round 3's sample-mask approach was
// wrong" heading for the full history).
//
// Round 3 tried to recover "how many of this pixel's samples does the
// layer's own geometry really cover" from the *resolved* `layer_tex`'s
// alpha alone (`round(layer.a * SAMPLE_COUNT)`), on the theory that a
// resolved alpha of (say) 0.5 at 4x MSAA means "2 of 4 samples are inside".
// That theory is simply wrong: the resolved alpha is `material_alpha *
// geometric_coverage`, and once those two multiply together into one
// scalar, there is no way to pull them back apart — a fully-covered pixel
// painted with a *translucent* material (shadcn's own `/30`-opacity Outline
// fill, alpha well under 0.1: `theme.rs`'s own
// `outline_fill_stays_a_faint_tint_not_a_solid_swatch`-style assertion) and
// a fully-opaque material's partially-covered AA edge can resolve to the
// exact same low alpha, yet need opposite treatment (write every sample vs.
// write almost none). Round 3's formula always chose the AA-edge
// interpretation, so a low-but-uniform material alpha rounded down to zero
// `covered` samples everywhere, discarding the widget's entire fill.
//
// Fixed here by not resolving at all: `layer_tex_ms` is the *raw*
// multisampled attachment the layer's own children drew into
// (`DisabledLayerCompositor::layer_msaa_view`), so the real, unresolved
// per-sample content still exists to read. Declaring `@builtin(sample_index)`
// as a parameter puts this fragment shader into per-sample invocation mode
// (WGSL/WebGPU, matching HLSL `SV_SampleIndex`/GLSL `gl_SampleID`): the GPU
// runs one invocation per live sample and writes each one's own
// `@location(0)` output to *only* that sample — never broadcast to the
// others — so a `discard` here drops exactly one sample, not the whole
// pixel, and a write here touches exactly one sample, not every one. No
// rounding, no coverage-fraction reconstruction, no `sample_mask` output:
// each sample is treated with precisely its own real stored value, the
// same `composite_sample` formula `fs_composite_1x` already uses on its one
// resolved value.
@fragment
fn fs_composite_msaa(
    in: FullscreenVsOut,
    @builtin(sample_index) sample_index: u32,
) -> @location(0) vec4<f32> {
    let coord = vec2<i32>(in.pos.xy);
    let layer = textureLoad(layer_tex_ms, coord, i32(sample_index));
    if (layer.a <= 0.0) {
        discard;
    }
    let backdrop_lin = textureSample(backdrop_tex, tex_sampler, in.uv).rgb;
    return composite_sample(layer, backdrop_lin);
}
