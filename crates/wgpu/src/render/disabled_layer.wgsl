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

// Pipeline-overridable constant (#533 review round 3): this composite
// pipeline is built once per `DisabledLayerCompositor`, at exactly the
// surrounding `Renderer`'s own MSAA `sample_count` (1 or
// `MSAA_SAMPLE_COUNT_PREF`, currently 4) — baked in at pipeline-creation
// time via `PipelineCompilationOptions::constants`, never a per-draw
// uniform, since it never changes after `DisabledLayerCompositor::new`.
// `fs_composite` below uses it to turn a continuous coverage fraction into
// a discrete, correctly-sized `sample_mask`.
override SAMPLE_COUNT: u32 = 1u;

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

struct FsCompositeOut {
    @location(0) color: vec4<f32>,
    @builtin(sample_mask) mask: u32,
}

@fragment
fn fs_composite(in: FullscreenVsOut) -> FsCompositeOut {
    let layer = textureSample(layer_tex, tex_sampler, in.uv);

    // #533 review round 3: this draw's own geometry is one oversized
    // fullscreen triangle, scissored only to the *bounding* rect of the
    // widget's `rect` — a rounded-corner widget leaves real pixels inside
    // that rect, at its corners and along its own AA edges, where `layer.a`
    // is zero or merely fractional (the layer's own `quad_color` coverage-
    // based antialiasing). This pipeline's `multisample.count` can be > 1
    // (matches the live MSAA attachment — see
    // `DisabledLayerCompositor::layer_msaa_view`'s own doc); a plain
    // *replace* write at such a pixel broadcasts one resolved-average
    // value into *every* sample uniformly, discarding whatever per-sample
    // variance an earlier antialiased edge at that exact pixel (another
    // widget's own rounded corner, a card's border, anything occupying the
    // same screen pixel) had left behind — round 2's fix only caught the
    // `layer.a == 0.0` case (a plain `discard`); round 3's review found
    // the same corruption still happens at any *fractional* `layer.a`,
    // since the old code still replaced every sample there too.
    //
    // Fixed properly via `@builtin(sample_mask)`: convert the continuous
    // coverage fraction `layer.a` into a discrete count of this pixel's
    // `SAMPLE_COUNT` samples to actually touch (`covered`, rounded to the
    // nearest whole sample), and write only to that many low bits of the
    // output sample mask. The GPU leaves every *unmasked* sample's stored
    // value in the live attachment completely untouched — the same
    // per-sample no-op `discard` gave the all-zero case, generalized to
    // every fractional coverage in between. See `disabled_layer.rs`'s own
    // `composite_preserves_msaa_samples_at_partial_layer_coverage` for the
    // regression this pins (a later overlapping draw after a partially-
    // covered composite).
    //
    // `SAMPLE_COUNT == 1` (MSAA unsupported/disabled) is handled as its
    // own case below rather than falling into the same math: with exactly
    // one sample, there is no sub-pixel structure to preserve at all — the
    // live attachment's one "sample" simply *is* the whole pixel — so
    // `covered` could only ever round to 0 or 1, turning every fractional
    // coverage into a hard on/off flicker and destroying the smooth AA
    // blend every non-MSAA test in this module (and the embedded/browser
    // renderer, which never runs this pipeline at all, let alone at
    // `sample_count > 1`) already correctly relies on.
    let backdrop_lin = textureSample(backdrop_tex, tex_sampler, in.uv).rgb;
    var out: FsCompositeOut;
    out.mask = 0xFFFFFFFFu;
    if (SAMPLE_COUNT == 1u) {
        if (layer.a <= 0.0) {
            discard;
        }
        let enabled_lin = layer.rgb + backdrop_lin * (1.0 - layer.a);
        let mixed_srgb_1x = mix(linear_to_srgb(backdrop_lin), linear_to_srgb(enabled_lin), 0.5);
        out.color = vec4<f32>(srgb_to_linear(mixed_srgb_1x), 1.0);
        return out;
    }

    let covered = u32(round(clamp(layer.a, 0.0, 1.0) * f32(SAMPLE_COUNT)));
    if (covered == 0u) {
        discard;
    }
    if (covered < SAMPLE_COUNT) {
        out.mask = (1u << covered) - 1u;
    }

    // Every sample this mask actually writes to is treated as if it were
    // a sample point genuinely *inside* the layer's own shape — i.e. at
    // full, undiluted coverage — not re-diluted by the pixel's own
    // *average* coverage a second time (that average already decided how
    // many samples get touched at all, via `covered` above; using it again
    // inside the per-sample color would double-count the same partial
    // coverage). Recovering the real, un-premultiplied "enabled" color
    // from the resolved premultiplied average (`layer.rgb / layer.a`)
    // relies on the same coverage/color-independence assumption every
    // other coverage-based AA formula in this crate already makes (the
    // edge's own color doesn't vary across the AA ramp, only its coverage
    // does).
    let straight_rgb = layer.rgb / max(layer.a, 0.0001);

    // The CSS `opacity: 0.5` group-opacity lerp, always direct sRGB,
    // applied at full strength for a sample this mask marks as covered —
    // unrelated to (and not re-multiplied by) the coverage fraction above.
    let mixed_srgb = mix(linear_to_srgb(backdrop_lin), linear_to_srgb(straight_rgb), 0.5);
    out.color = vec4<f32>(srgb_to_linear(mixed_srgb), 1.0);
    return out;
}
