// The MSAA half of the disabled-widget "group opacity" compositor (#533) —
// see `disabled_layer_1x.wgsl`'s own top doc for the shared "why" and the
// composite math; this file covers only what needs real multisampling.
//
// #533 review round 6: this is a *separate WGSL module* from the 1x one,
// not a second entry point in the same file (which is what both used to
// be, through round 5). Both entry points below declare
// `@builtin(sample_index)`, which `naga::valid::Validator` only accepts
// when the device's capability set includes `Capabilities::MULTISAMPLED_SHADING`
// — set from the adapter's own `wgpu::DownlevelFlags::MULTISAMPLED_SHADING`
// bit (confirmed against `wgpu-core`'s own `wgpu-naga-bridge` crate, which
// is what actually builds the validator `device.create_shader_module` runs
// every module through). `naga`/`wgpu-core` validate a shader *module* as a
// whole at creation time, against *every* entry point it contains, before
// any pipeline picks one of them — so on an adapter lacking that
// capability, creating one module containing both this file's entry points
// and `disabled_layer_1x.wgsl`'s `fs_composite_1x` failed validation
// outright, refusing to start the native renderer even when it had picked
// `sample_count <= 1` (no MSAA in use at all) or the scene had no disabled
// widget in it — module creation happens unconditionally in
// `DisabledLayerCompositor::new`, before any of that is known. Splitting
// the per-sample entry points into their own module, built only when
// `sample_count > 1`, fixes that: an adapter without the capability now
// only ever sees `disabled_layer_1x.wgsl`, because `Renderer::new` already
// forces `sample_count` to `1` for exactly that adapter (see
// `pick_sample_count`'s own doc for why the whole renderer degrades rather
// than giving this one compositor a separate fallback path).
//
// `fs_composite_msaa` has declared `@builtin(sample_index)` since #533
// review round 4 (the fix that replaced round 3's broken sample-mask
// approach) — this startup-failure bug predates round 5's backdrop change
// and round 6's own module split; the split is what exposes and fixes it,
// not what introduced it.

struct FullscreenVsOut {
    @builtin(position) pos: vec4<f32>,
    @location(0) uv: vec2<f32>,
};

// A scissor rect's own top-left origin, in physical pixels — #533 review
// round 5: the MSAA backdrop snapshot (unlike the 1x one) is allocated no
// bigger than the scissor itself (never the whole window — see
// `DisabledLayerCompositor::ensure_backdrop_snapshot`'s own doc for why a
// full-window 4x MSAA snapshot would just trade one oversized-allocation
// finding for another), so both the shader that fills it
// (`fs_copy_backdrop_sample`) and the one that reads it back
// (`fs_composite_msaa`) must translate between the live attachment's
// window-absolute coordinates and the snapshot's own scissor-local ones.
struct ScissorOrigin {
    x: u32,
    y: u32,
    opacity: f32,
    unorm_scale: f32,
};

// #533 review round 4: the *raw*, still-multisampled layer attachment —
// bound only by `fs_composite_msaa`. Reading this directly via `textureLoad`
// (no sampler — multisampled textures can't be sampled, only loaded) is
// what makes `fs_composite_msaa` correct where round 3's resolved-and-
// rounded approach was not: see that function's own doc for the full "why".
@group(0) @binding(3) var layer_tex_ms: texture_multisampled_2d<f32>;

// #533 review round 5: the per-sample backdrop snapshot `fs_composite_msaa`
// reads instead of a resolved one — see this file's own top doc (round 5's
// part) and `fs_composite_msaa`'s own doc for why resolving it lost real
// per-sample divergence.
@group(0) @binding(4) var backdrop_tex_ms: texture_multisampled_2d<f32>;
@group(0) @binding(5) var<uniform> composite_origin: ScissorOrigin;

// #533 review round 5: the backdrop-snapshot *copy* pass's own bindings —
// a completely separate pipeline/bind group from the composite ones above
// (see `fs_copy_backdrop_sample`'s own doc), just sharing this one WGSL
// module. `copy_source_ms` is the live attachment being snapshotted (the
// composite's own `draw_target`, before this widget's composite draw runs).
@group(0) @binding(6) var copy_source_ms: texture_multisampled_2d<f32>;
@group(0) @binding(7) var<uniform> copy_origin: ScissorOrigin;

// Oversized full-screen triangle — identical to `disabled_layer_1x.wgsl`'s
// own copy (and `backdrop.wgsl`'s/`present.wgsl`'s), duplicated rather than
// shared across the two disabled-layer modules (#533 review round 6's
// module split; see `disabled_layer_1x.wgsl`'s own top doc for why).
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

// linear <-> sRGB — identical to `disabled_layer_1x.wgsl`'s own copy; see
// that file's own doc for why every shader here carries its own rather than
// sharing one (no WGSL `#include` this build has).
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

fn color_fraction(
    numerator: vec3<f32>, denominator: vec3<f32>, fallback: vec3<f32>,
) -> vec3<f32> {
    let nonzero = denominator != vec3<f32>(0.0);
    let safe_denominator = select(vec3<f32>(1.0), denominator, nonzero);
    return clamp(select(fallback, numerator / safe_denominator, nonzero), vec3<f32>(0.0), vec3<f32>(1.0));
}

// Nearest byte, with half-byte ties toward the lower byte. Translating by
// an integer translates the result by that integer, including at ties.
fn round_bytes(value: vec3<f32>) -> vec3<f32> {
    return ceil(value - vec3<f32>(0.5));
}

fn output_alpha(backdrop: f32, layer: f32, opacity: f32, scale: f32) -> f32 {
    if (scale > 0.0) {
        // Keep each sample's nearest source-over alpha. Only RGB needs to
        // distribute the resolve-fit residual across covered samples.
        let b = round(backdrop * scale);
        let l = round(layer * scale);
        // Compare with the half-byte threshold before dividing. A GPU's
        // approximate reciprocal can otherwise move an exact tie upward.
        let numerator = opacity * l * (scale - b);
        let lower = floor(numerator / scale);
        let increment = select(0.0, 1.0, numerator > (lower + 0.5) * scale);
        return (b + lower + increment) / scale;
    }
    return backdrop + opacity * layer * (1.0 - backdrop);
}

fn composite_translucent(
    backdrop_rgb: vec3<f32>, at_output_alpha: vec4<f32>,
    sum_backdrop: vec4<f32>, sum_enabled: vec4<f32>,
    sum_uncovered: vec4<f32>, sum_covered_at_output_alpha: vec4<f32>,
    prior_backdrop: vec3<f32>, prior_at_output_alpha: vec4<f32>,
    opacity: f32, scale: f32,
) -> vec4<f32> {
    // Work in sums so the sample count cancels. Compute group opacity in
    // premultiplied sRGB from the two resolved appearances. Premultiply the
    // resulting straight color by the alpha the resolve will actually see,
    // then subtract the RGB already supplied by untouched samples.
    let b = linear_to_srgb(sum_backdrop.rgb / select(sum_backdrop.a, 1.0, sum_backdrop.a == 0.0))
        * sum_backdrop.a;
    let e = linear_to_srgb(sum_enabled.rgb / sum_enabled.a) * sum_enabled.a;
    let alpha_sum = mix(sum_backdrop.a, sum_enabled.a, opacity);
    let stored_alpha_sum = sum_uncovered.a + sum_covered_at_output_alpha.a;
    let covered_target = srgb_to_linear(mix(b, e, opacity) / alpha_sum) * stored_alpha_sum
        - sum_uncovered.rgb;

    // Find a shared RGB blend between the covered backdrop and enabled
    // colors at the output alpha. The same factor distributes over the sum.
    let alpha = at_output_alpha.a;
    let start = sum_backdrop.rgb - sum_uncovered.rgb;
    let end = sum_covered_at_output_alpha.rgb;
    let k = color_fraction(covered_target - start, end - start, vec3<f32>(opacity));
    let rgb = mix(backdrop_rgb, at_output_alpha.rgb, k);
    let rgb_sum = mix(start, end, k);

    // If the target lies beyond those endpoints, use the remaining room
    // toward black or premultiplied white. This also handles a target
    // outside the range attainable with fixed uncovered samples and alpha.
    let delta = covered_target - rgb_sum;
    let brighten = delta > vec3<f32>(0.0);
    let headroom = select(-rgb_sum, vec3<f32>(sum_covered_at_output_alpha.a) - rgb_sum, brighten);
    let adjustment = color_fraction(delta, headroom, vec3<f32>(0.0));
    let black = vec3<f32>(0.0);
    let fitted = mix(rgb, select(black, vec3<f32>(alpha), brighten), adjustment);

    // Alpha is rounded per sample before fitting RGB, giving each sample an
    // integer byte budget. Prefix differences distribute RGB rounding error
    // across covered samples while keeping each channel within that budget.
    if (scale > 0.0) {
        let prior_rgb = mix(prior_backdrop, prior_at_output_alpha.rgb, k);
        let prior_fitted = mix(prior_rgb, select(black, vec3<f32>(prior_at_output_alpha.a), brighten), adjustment);
        let quantized = round_bytes((prior_fitted + fitted) * scale) - round_bytes(prior_fitted * scale);
        // Guard the premultiplied bound against floating-point error.
        return vec4<f32>(clamp(quantized, black, vec3<f32>(round(alpha * scale))) / scale, alpha);
    }
    return vec4<f32>(fitted, alpha);
}

// #533 review round 5: fills `backdrop_tex_ms` (scissor-local, one sample
// per live sample) from `copy_source_ms` (the live attachment, window-
// absolute) *before* the main composite pass opens — a draw, not
// `copy_texture_to_texture`, because `wgpu-core`'s own copy validation
// forbids a partial-rect copy of a multisampled texture (full-size only;
// see `DisabledLayerCompositor::composite`'s own doc). Declaring
// `@builtin(sample_index)` puts this into the same per-sample invocation
// mode `fs_composite_msaa` uses, so each live sample is read and written
// individually rather than through any resolve.
//
// The destination is drawn scissored to exactly `(0, 0, scissor.width,
// scissor.height)` by the caller (never the snapshot texture's own full
// allocated size, which — per `ensure_backdrop_snapshot`'s "grow, never
// shrink" doc — may be larger, left over from an earlier, bigger widget).
// That keeps every `copy_origin + local` lookup into `copy_source_ms` inside
// the live attachment's own bounds, since `copy_origin` is already a valid,
// already-clamped scissor rect's own top-left corner.
@fragment
fn fs_copy_backdrop_sample(
    in: FullscreenVsOut,
    @builtin(sample_index) sample_index: u32,
) -> @location(0) vec4<f32> {
    let local = vec2<i32>(in.pos.xy);
    let origin = vec2<i32>(i32(copy_origin.x), i32(copy_origin.y));
    return textureLoad(copy_source_ms, local + origin, i32(sample_index));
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
// fill, alpha well under 0.1) and a fully-opaque material's partially-
// covered AA edge can resolve to the exact same low alpha, yet need
// opposite treatment (write every sample vs. write almost none). Round 3's
// formula always chose the AA-edge interpretation, so a low-but-uniform
// material alpha rounded down to zero `covered` samples everywhere,
// discarding the widget's entire fill.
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
// coverage-fraction reconstruction or `sample_mask` output is needed:
// each invocation knows its actual stored input sample (#533
// review round 8 changed *what* gets computed from those values — see
// this function's own doc below — not this per-sample write discipline).
//
// #533 review round 5: the backdrop side of this now gets the same
// treatment — `backdrop_tex_ms` is read per sample too (`coord - origin`
// translates this fragment's window-absolute position into the scissor-
// local coordinate the snapshot was captured at), instead of resolving it
// away via `textureSample`. See `disabled_layer_1x.wgsl`'s own top doc for
// why a resolved backdrop under MSAA was a real, reachable bug (a rotated
// image's edge), not merely a theoretical one.
//
// #533 review round 8: round 5's own fix above introduced a *different*
// bug at a widget's own partially-covered AA edge. `composite_sample`'s
// 50% group-opacity mix is a *non-linear* operation (it runs in sRGB-
// encoded space, `disabled_dim`'s own documented, deliberate choice — see
// `components::button::disabled_dim`/`composite_over`'s own doc), and a
// non-linear
// per-sample operation does not commute with the hardware's own MSAA
// resolve, which always averages the *stored* per-sample values linearly.
// Applying the mix to each sample individually (what this function used
// to do, both before and after round 5) and letting the hardware average
// those *already-mixed* values gives a materially different, and wrong,
// final color than mixing once, correctly, against the pixel's real
// coverage-resolved appearance. The review's own worked example: an
// opaque black edge truly covering 2 of 4 samples over a plain white
// backdrop. The *real* enabled (non-disabled) look of that edge, resolved
// correctly, is sRGB ≈188 (a plain 50/50 linear-space coverage average of
// black and white); the *correct* disabled look folds one more 50% group-
// opacity step on top of that, toward the backdrop, in sRGB-direct space:
// `mix(188, 255, 0.5) ≈ 221`. The old per-sample-then-resolve code instead
// produced ≈204 — not even between the two references above, because
// averaging two *already sRGB-mixed-then-linearized* values in linear
// space is not equivalent to mixing once after a correct linear-space
// coverage resolve.
//
// Fixed by computing the exact linear-space blend factor `k` that makes
// *this* resolve land on the correct value, then writing each covered
// sample as `mix(backdrop, enabled, k)` — never a single flattened value
// broadcast to every sample (round 3's own mistake, see this function's
// own doc above), so round 5's real per-sample backdrop divergence still
// reaches the output everywhere both the widget's own coverage *and* the
// backdrop's own content vary together at one pixel. Only where every
// sample is covered uniformly (no AA edge from the widget's own geometry
// at all — `composite_preserves_the_backdrops_own_per_sample_divergence_under_msaa`'s
// own scenario) does this `k`-weighted write provably collapse to the
// exact same number a flat resolve-then-mix would give: that is not a
// loss of precision, it is the CSS group-opacity semantic (one logical
// pixel, one real backdrop to blend 50% toward) being mathematically
// forced once every sample already carries the same enabled appearance —
// see that test's own updated doc for the full derivation.
//
// For an opaque backdrop, let `backdrop_lin`/`enabled_lin` be each sample's own real
// backdrop and (undimmed) enabled-appearance color (`enabled_lin` happens
// to equal `backdrop_lin` wherever `layer.a == 0`, i.e. every uncovered
// sample, which this function still never writes at all — see the
// `discard` below, unchanged from round 4). Let `rb`/`re` be those two
// values *averaged over every sample this pixel has* (covered and
// uncovered alike — what the hardware resolve would give for each on its
// own). The correct CSS value — `css_target` in the code below — is
// `srgb_to_linear(mix(linear_to_srgb(rb), linear_to_srgb(re), 0.5))`.
// Choosing `k = (css_target - rb) / (re - rb)` per channel and writing
// `mix(backdrop_this, enabled_this, k)` to every *covered* sample
// (discarding every uncovered one, so it keeps its own already-correct
// `backdrop_this`) makes the hardware's own linear average work out
// *exactly* to `css_target`: averaging a linear expression (`mix` at a
// fixed `k`) distributes over the average, so the resolved result is
// `rb + k*(re - rb) = css_target`, algebraically, for any split of
// covered/uncovered samples and any per-sample divergence within each
// group — not just this function's own hand-derivable worked example.
// `k` is clamped to `[0, 1]` only as floating-point-rounding insurance
// (it is mathematically already in that range, since `css_target` always
// lies between `rb` and `re` by construction), and `re == rb` (a
// vanishing denominator — the widget's own color coincides with its
// backdrop) falls back to the uncontroversial `k = 0.5`, since
// `css_target` then also equals `rb` regardless of `k`'s own value.
@fragment
fn fs_composite_msaa(
    in: FullscreenVsOut,
    @builtin(sample_index) sample_index: u32,
) -> @location(0) vec4<f32> {
    let coord = vec2<i32>(in.pos.xy);
    let origin = vec2<i32>(i32(composite_origin.x), i32(composite_origin.y));

    let this_layer = textureLoad(layer_tex_ms, coord, i32(sample_index));
    if (this_layer.a <= 0.0) {
        discard;
    }
    let this_backdrop = textureLoad(backdrop_tex_ms, coord - origin, i32(sample_index));
    let opacity = composite_origin.opacity;
    if (opacity == 0.0) {
        return this_backdrop;
    }
    let this_enabled = this_layer + this_backdrop * (1.0 - this_layer.a);
    if (opacity == 1.0) {
        return this_enabled;
    }

    // Average every sample's own real backdrop/enabled-appearance pair —
    // not just this invocation's own `sample_index` — so `k` below is the
    // same, correct value in every one of this pixel's invocations
    // (covered or not; only the covered ones ever write it).
    let sample_total = i32(textureNumSamples(layer_tex_ms));
    let scale = composite_origin.unorm_scale;
    var sum_backdrop = vec4<f32>(0.0);
    var sum_uncovered = vec4<f32>(0.0);
    var sum_enabled = vec4<f32>(0.0);
    var sum_covered_at_output_alpha = vec4<f32>(0.0);
    var prior_backdrop = vec3<f32>(0.0);
    var prior_at_output_alpha = vec4<f32>(0.0);
    var opaque_backdrop = true;
    for (var s = 0; s < sample_total; s = s + 1) {
        let l = textureLoad(layer_tex_ms, coord, s);
        let b = textureLoad(backdrop_tex_ms, coord - origin, s);
        opaque_backdrop = opaque_backdrop && b.a >= 1.0;
        let e = l + b * (1.0 - l.a);
        sum_backdrop += b;
        sum_enabled += e;
        if (l.a > 0.0) {
            let alpha = output_alpha(b.a, l.a, opacity, scale);
            let at_output_alpha = vec4<f32>(e.rgb * (alpha / e.a), alpha);
            sum_covered_at_output_alpha += at_output_alpha;
            if (s < i32(sample_index)) {
                prior_backdrop += b.rgb;
                prior_at_output_alpha += at_output_alpha;
            }
        } else {
            sum_uncovered += b;
        }
    }
    if (!opaque_backdrop) {
        let alpha = output_alpha(this_backdrop.a, this_layer.a, opacity, scale);
        return composite_translucent(
            this_backdrop.rgb, vec4<f32>(this_enabled.rgb * (alpha / this_enabled.a), alpha),
            sum_backdrop, sum_enabled, sum_uncovered, sum_covered_at_output_alpha,
            prior_backdrop, prior_at_output_alpha, opacity, scale,
        );
    }

    let resolved_backdrop = sum_backdrop.rgb / f32(sample_total);
    let resolved_enabled = sum_enabled.rgb / f32(sample_total);
    let css_target = srgb_to_linear(mix(
        linear_to_srgb(resolved_backdrop),
        linear_to_srgb(resolved_enabled),
        opacity,
    ));
    let denom = resolved_enabled - resolved_backdrop;
    let denom_is_safe = abs(denom) > vec3<f32>(1e-6);
    let safe_denom = select(vec3<f32>(1.0), denom, denom_is_safe);
    let k = clamp(
        select(vec3<f32>(opacity), (css_target - resolved_backdrop) / safe_denom, denom_is_safe),
        vec3<f32>(0.0),
        vec3<f32>(1.0),
    );

    return vec4<f32>(mix(this_backdrop.rgb, this_enabled.rgb, k), 1.0);
}
