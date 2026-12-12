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

// Shared group-opacity math — identical to `disabled_layer_1x.wgsl`'s own
// copy. `fs_composite_1x` (that file) passes the whole resolved pixel;
// `fs_composite_msaa` (this file) passes one real, untouched MSAA sample.
// Round 2's fix (#533 review round 2), unchanged since.
fn composite_sample(layer: vec4<f32>, backdrop_lin: vec3<f32>) -> vec4<f32> {
    let enabled_lin = layer.rgb + backdrop_lin * (1.0 - layer.a);
    let mixed_srgb = mix(linear_to_srgb(backdrop_lin), linear_to_srgb(enabled_lin), 0.5);
    return vec4<f32>(srgb_to_linear(mixed_srgb), 1.0);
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
// rounding, no coverage-fraction reconstruction, no `sample_mask` output:
// each sample is treated with precisely its own real stored value, the
// same `composite_sample` formula `fs_composite_1x` already uses on its one
// resolved value.
//
// #533 review round 5: the backdrop side of this now gets the same
// treatment — `backdrop_tex_ms` is read per sample too (`coord - origin`
// translates this fragment's window-absolute position into the scissor-
// local coordinate the snapshot was captured at), instead of resolving it
// away via `textureSample`. See `disabled_layer_1x.wgsl`'s own top doc for
// why a resolved backdrop under MSAA was a real, reachable bug (a rotated
// image's edge), not merely a theoretical one.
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
    let origin = vec2<i32>(i32(composite_origin.x), i32(composite_origin.y));
    let backdrop_lin = textureLoad(backdrop_tex_ms, coord - origin, i32(sample_index)).rgb;
    return composite_sample(layer, backdrop_lin);
}
