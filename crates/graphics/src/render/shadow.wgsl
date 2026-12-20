// Analytic blurred-rounded-rect shadow pipeline for `Primitive::Shadow`
// (#481 round 8). One continuous per-fragment signed-distance evaluation
// against the shadow's own (un-expanded) rect/corner radii, offset by
// `hard_amount` (CSS `spread`) and fed through a falloff of width
// `blur_extent` (CSS `blur_radius * 0.7`, #516) — no discrete layers, no
// separate core/ring draws, nothing for two independently-antialiased
// shapes to disagree about at a shared boundary, because there is only one
// shape and one draw.
//
// Replaces #481 rounds 1-7's layered ring/core approximation entirely
// (see `components::shadow::emit_shadow`'s own doc for why): round 7 fixed
// a winding-rule bug between a ring's two nested contours, but round 8
// found a *second*, structurally distinct bug in the same layered
// approach — a visible seam at the core/ring boundary itself, because the
// two were two separately-antialiased draws composited via `src-over`
// rather than one continuous function. Rounds 1, 3, 4, and 7 already each
// found a distinct bug in discrete layering; this shader has no layers
// left to disagree with each other.
//
// #507 adds a directional cast offset (`Shadow::offset_x`/`offset_y`) with
// no change to this file at all: `render::shadow::shadow_vertices` shifts
// the reference origin `local_pos` is built from (and the drawn quad) by
// the offset before this shader ever runs, so every fragment's `local_pos`
// already reads as if the shape itself sat at the offset position — the
// SDF below only ever sees a position relative to that (already-shifted)
// origin and `rect_size`'s own center, never an absolute coordinate, so it
// has nothing offset-specific left to do.

struct VertexInput {
    @location(0) position: vec3<f32>,
    @location(1) local_pos: vec2<f32>,
    @location(2) rect_size: vec2<f32>,
    // Per-corner radii of the shadow's own (un-expanded) rect, in the same
    // order `CornerRadii` uses: top-left, top-right, bottom-right,
    // bottom-left.
    @location(3) corner_radii: vec4<f32>,
    @location(4) hard_amount: f32,
    @location(5) blur_extent: f32,
    // Already linearized (`Color::to_linear_rgba`) with `effective_alpha`
    // (`color.a * 0.6`, #430/#442's own calibration) baked into alpha.
    @location(6) color: vec4<f32>,
};

struct VertexOutput {
    @builtin(position) clip_position: vec4<f32>,
    @location(0) local_pos: vec2<f32>,
    @location(1) rect_size: vec2<f32>,
    @location(2) corner_radii: vec4<f32>,
    @location(3) hard_amount: f32,
    @location(4) blur_extent: f32,
    @location(5) color: vec4<f32>,
};

@vertex
fn vs_shadow(input: VertexInput) -> VertexOutput {
    var output: VertexOutput;
    output.clip_position = vec4<f32>(input.position, 1.0);
    output.local_pos = input.local_pos;
    output.rect_size = input.rect_size;
    output.corner_radii = input.corner_radii;
    output.hard_amount = input.hard_amount;
    output.blur_extent = input.blur_extent;
    output.color = input.color;
    return output;
}

// The one radius that applies to quadrant `p` (relative to the rect's own
// center, `y` increasing downward — `local_pos`'s own convention): left
// vs. right is `p.x`'s sign, top vs. bottom is `p.y`'s sign (negative is
// up, since `local_pos` is zero at the rect's top edge).
fn corner_radius_for(p: vec2<f32>, radii: vec4<f32>) -> f32 {
    let top = p.y <= 0.0;
    let left = p.x <= 0.0;
    if left {
        return select(radii.w, radii.x, top); // bottom-left (w) / top-left (x)
    }
    return select(radii.z, radii.y, top); // bottom-right (z) / top-right (y)
}

// Signed distance from `p` (relative to the box's center) to a rounded
// rect of half-size `b`, with one independent radius per corner — the
// standard rounded-box SDF (`image.wgsl`'s `rounded_box_sdf`), generalized
// from one shared radius to `corner_radius_for`'s own per-quadrant pick.
// Negative inside, positive outside, zero on the boundary. Offsetting this
// by a constant (see `fs_shadow` below) grows the box *and* every corner's
// own radius by that same amount — exactly CSS `box-shadow`'s spread
// semantics (`components::card`'s `build_rounded_rect_border_path` doc has
// the same identity for a border's inset) — so the hard-expanded shape's
// corners track the un-expanded rect's own arc centers for free, with no
// separate per-layer radius growth to compute.
fn sd_round_box(p: vec2<f32>, b: vec2<f32>, radii: vec4<f32>) -> f32 {
    let r = corner_radius_for(p, radii);
    let q = abs(p) - b + vec2<f32>(r, r);
    return min(max(q.x, q.y), 0.0) + length(max(q, vec2<f32>(0.0, 0.0))) - r;
}

// Shared by both fragment entry points below.
fn shadow_color(input: VertexOutput) -> vec4<f32> {
    let centered = input.local_pos - input.rect_size * 0.5;
    let half_size = input.rect_size * 0.5;
    let sdf = sd_round_box(centered, half_size, input.corner_radii);

    // `s`: distance to the *spread*-expanded boundary (negative inside).
    // `w`: the blur falloff's own width — `0.0` for a pure `spread` with no
    // blur at all, in which case the clamp below degenerates to exactly a
    // one-physical-pixel analytic-AA edge at `s == 0`, identical in shape
    // to every other coverage mask in this crate (`image.wgsl`'s own
    // `clamp(0.5 - sdf, 0, 1)`) and to what a single flat `blur_radius:
    // 0.0` layer already painted pre-#481 — so `blur_radius` going from
    // exactly `0.0` to a tiny positive value changes this denominator by a
    // negligible fraction, not a whole extra composited layer (#481 round
    // 7's bug).
    let s = sdf - input.hard_amount;
    let w = max(input.blur_extent, 0.0);
    // `s`, `w`, and `hard_amount` are all authored in the shadow's own
    // *logical*-pixel space (`render::shadow::shadow_vertices`'s own
    // `local_pos`/`rect_size`), not the framebuffer's physical-pixel grid
    // — on a host that renders at a device pixel ratio above 1 (`mikui-
    // web`'s `webgpu-canvas`, #481 round 9 review), one logical pixel
    // spans more than one physical pixel, so a *fixed* `0.5`/`1.0`
    // fringe-width constant here would feather a hard edge across that
    // many physical pixels instead of one. `fwidth(s)` reads the GPU's own
    // screen-space derivative of `s` — how much `s` actually changes
    // across one physical pixel step, at whatever the real device pixel
    // ratio is — so scaling the fringe by it keeps the ramp exactly one
    // physical pixel wide at any scale, with no device-pixel-ratio value
    // threaded in from the CPU side at all. Already proven to work on
    // this crate's CI Lavapipe/Vulkan backend by `mikui-vector2d-wgpu`'s
    // `slug.wgsl`, which derives its own glyph-coverage AA the same way.
    // `max(..., 1e-4)` only guards the division below against a
    // theoretical zero-gradient fragment; `sd_round_box`'s gradient
    // magnitude is 1 almost everywhere, so `fwidth(s)` is never actually
    // near zero in practice.
    let aa = max(fwidth(s), 0.0001);
    let coverage = 1.0 - clamp((s + aa * 0.5) / (w + aa), 0.0, 1.0);

    let alpha = input.color.a * coverage;
    return vec4<f32>(input.color.rgb, alpha);
}

// Standalone/native-renderer entry point: `input.color` is already linear
// (`Color::to_linear_rgba`), and this draws into the linear intermediate
// target, with the sRGB encode deferred to the separate present pass — see
// `ui_triangles.wgsl`'s own `fs_ui_triangles` doc.
@fragment
fn fs_shadow(input: VertexOutput) -> @location(0) vec4<f32> {
    return shadow_color(input);
}

// #511: a `ScrollArea`'s rounded content clip, applied to a shadow cast by
// content inside it — same `ClipMask`/`ClipMaskEntry` shape and
// `max`-over-entries analytic coverage ramp as `ui_triangles.wgsl`'s own
// `clip_mask_coverage` (duplicated per-shader-file, no WGSL cross-module
// include). A ramp, not a hard discard: `shadow_color`'s own falloff is
// already a soft edge, blended (`BlendState::ALPHA_BLENDING`, unlike
// `backdrop.wgsl`'s composite pass) — see that file's own doc for why a
// hard cut only belongs in a blend-disabled pass. Only the two
// `_clip_masked` entry points below read this binding — `fs_shadow`/
// `fs_shadow_encode_srgb` above are untouched, so the pipeline every
// standalone GPU acceptance test in this crate builds via
// `build_shadow_pipeline` keeps its original single-bind-group (in this
// case zero-bind-group) layout, unchanged.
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

@group(0) @binding(0) var<storage, read> clip_mask: ClipMask;

fn clip_mask_coverage(frag_pos: vec2<f32>) -> f32 {
    if (clip_mask.len == 0u) {
        return 1.0;
    }
    let dpr = vec2<f32>(clip_mask.dpr_x, clip_mask.dpr_y);
    let p = frag_pos / dpr;
    var max_d = -1e9;
    for (var i = 0u; i < clip_mask.len; i = i + 1u) {
        let e = clip_mask.entries[i];
        // #511 second review round 2: `sd_round_box` doesn't clamp `radii`
        // itself (unlike every other clip-mask SDF helper's own
        // `clip_mask_*_for`) because its only pre-existing caller
        // (`shadow_color`, below) already gets pre-clamped radii from
        // `shadow_vertices`'s own `clamp_corner_radii` call, CPU-side.
        // `ClipMaskEntry.radii` never passes through that — clamp here,
        // at this one new call site, rather than inside `sd_round_box`
        // itself, so the primary shadow path's existing CPU-clamped
        // radii (which may be CSS-proportionally scaled per corner, not
        // just `min`-clamped) are never reprocessed by a second, looser
        // clamp.
        let clamped_radii = clamp(e.radii, vec4<f32>(0.0), vec4<f32>(min(e.half_size.x, e.half_size.y)));
        let d = sd_round_box(p - e.center, e.half_size, clamped_radii);
        max_d = max(max_d, d);
    }
    let px = 0.5 * (1.0 / dpr.x + 1.0 / dpr.y);
    return clamp(0.5 - max_d / px, 0.0, 1.0);
}

@fragment
fn fs_shadow_clip_masked(input: VertexOutput) -> @location(0) vec4<f32> {
    let color = shadow_color(input);
    let mask_coverage = clip_mask_coverage(input.clip_position.xy);
    return vec4<f32>(color.rgb, color.a * mask_coverage);
}

// linear -> sRGB OETF, matching `ui_triangles.wgsl`'s own `linear_to_srgb`
// (duplicated here rather than shared — each `.wgsl` file in this crate is
// its own self-contained `include_str!` unit).
// Mirrors mikui_color::linear_to_srgb (crates/color/src/srgb.rs); pinned by `wgsl_transfer_copies_match_mikui_color` and `wgsl_transfer_copies_agree_with_mikui_color_on_the_gpu` (crates/graphics/src/render/colour_transfer_pin.rs).
fn linear_to_srgb(c: vec3<f32>) -> vec3<f32> {
    let cutoff = c <= vec3<f32>(0.0031308);
    let lo = c * 12.92;
    let hi = 1.055 * pow(c, vec3<f32>(1.0 / 2.4)) - 0.055;
    return select(hi, lo, cutoff);
}

// Host-embedded entry point for a target format with no automatic sRGB
// encode on write (`EmbeddedColorSpace::EncodedUnorm`) — see
// `ui_triangles.wgsl`'s own `fs_ui_triangles_encode_srgb` doc for why this
// one case needs a manual OETF instead of the pass-through `fs_shadow`
// above.
@fragment
fn fs_shadow_encode_srgb(input: VertexOutput) -> @location(0) vec4<f32> {
    let color = shadow_color(input);
    return vec4<f32>(linear_to_srgb(color.rgb), color.a);
}

@fragment
fn fs_shadow_encode_srgb_clip_masked(input: VertexOutput) -> @location(0) vec4<f32> {
    let color = shadow_color(input);
    let mask_coverage = clip_mask_coverage(input.clip_position.xy);
    return vec4<f32>(linear_to_srgb(color.rgb), color.a * mask_coverage);
}
