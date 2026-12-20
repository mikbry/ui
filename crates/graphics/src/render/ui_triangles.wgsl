// 2D UI pipeline. Position is already in NDC (mapped on the CPU side from
// pixel-space scene coordinates by `gui_vertices`); the vertex shader passes
// it through unmodified. The fragment stage writes the per-vertex linear
// RGBA the host uploaded — no lighting, no AO, no tone-mapping. This is the
// load-bearing 2D slice ported from the upstream reference's overlay entry
// points, stripped of the unused normal / overlay / material varyings that
// only a lit 3D scene pass cares about.

struct VertexInput {
    @location(0) position: vec3<f32>,
    @location(1) color: vec4<f32>,
    // #496: the fields below feed `quad_color`'s per-fragment rounded-rect
    // SDF test. `local_pos` is the vertex's own pixel position relative to
    // the SDF reference box's origin (`gui_vertices`' convention — see that
    // function's doc comment); `rect_size`/`corner_radii`/`stroke_width`/
    // `stroke_color` are constant across a shape's own vertices. `aa_mode`
    // selects the test: `0.0` disables it (every triangle that isn't a
    // rounded `Quad` fill/stroke edge — text, icons, shadows, straight/
    // zero-radius quad edges, all always fully covered), `1.0` is fill-only,
    // `2.0` is fill *and* stroke combined into one shape (#502 review round
    // 2 — see `quad_color`'s own doc comment for why these can't be two
    // separate draws). `color` is always the fill color; `stroke_color` is
    // the border's own color, only meaningful at `aa_mode == 2.0`.
    @location(2) local_pos: vec2<f32>,
    @location(3) rect_size: vec2<f32>,
    @location(4) corner_radii: vec4<f32>,
    @location(5) stroke_width: f32,
    @location(6) stroke_color: vec4<f32>,
    @location(7) aa_mode: f32,
    // #267 review follow-up: the active transform's opacity (`1.0` for an
    // untransformed draw), applied to `quad_color`'s *final* output alpha
    // by both fragment entry points below — never pre-multiplied into
    // `color`/`stroke_color` here. `aa_mode == 2.0`'s fill+stroke combine
    // is non-linear in its two input alphas (`quad_color`'s own doc:
    // "stroke-over-fill, in premultiplied space"), so scaling `color.a`
    // and `stroke_color.a` independently before compositing does not
    // scale the composited result by the same factor — e.g. opacity 0.5
    // over an originally-opaque stroke yields a *0.75* final alpha, not
    // 0.5, if scaled this way. Scaling the already-composited alpha
    // afterward is exact for every `aa_mode`, including this one.
    @location(8) opacity: f32,
};

struct VertexOutput {
    @builtin(position) clip_position: vec4<f32>,
    @location(0) color: vec4<f32>,
    @location(1) local_pos: vec2<f32>,
    @location(2) rect_size: vec2<f32>,
    @location(3) corner_radii: vec4<f32>,
    @location(4) stroke_width: f32,
    @location(5) stroke_color: vec4<f32>,
    @location(6) aa_mode: f32,
    @location(7) opacity: f32,
};

@vertex
fn vs_ui_triangles(input: VertexInput) -> VertexOutput {
    var output: VertexOutput;
    output.clip_position = vec4<f32>(input.position, 1.0);
    output.color = input.color;
    output.local_pos = input.local_pos;
    output.rect_size = input.rect_size;
    output.corner_radii = input.corner_radii;
    output.stroke_width = input.stroke_width;
    output.stroke_color = input.stroke_color;
    output.aa_mode = input.aa_mode;
    output.opacity = input.opacity;
    return output;
}

// The corner radius quadrant `p` (relative to the box's own center) falls
// into — `radii` holds (top_left, top_right, bottom_right, bottom_left), the
// same field order `CornerRadii` uses CPU-side. Screen space is y-down, so
// `p.y < 0.0` is the *top* half, matching `gui_vertices`' local-pixel
// convention.
fn corner_radius_for(p: vec2<f32>, radii: vec4<f32>) -> f32 {
    let top = select(radii.x, radii.y, p.x > 0.0);
    let bottom = select(radii.w, radii.z, p.x > 0.0);
    return select(top, bottom, p.y > 0.0);
}

// Signed distance from `p` (relative to the box's own center) to a rounded
// rect of half-size `half_size`, one radius per corner (`radii`) — the
// independent-per-corner generalization of `image.wgsl`'s `rounded_box_sdf`
// (needed here since real `Quad`/`Shadow`/`Backdrop` callers, unlike
// `Image`, do use independent corner radii). Negative inside, positive
// outside, zero on the boundary. `r` is clamped to `half_size`'s shorter
// axis, same defense-in-depth `image.wgsl` applies (the CPU side already
// clamps via `clamp_corner_radii`).
fn rounded_box_sdf_corners(p: vec2<f32>, half_size: vec2<f32>, radii: vec4<f32>) -> f32 {
    let r = clamp(corner_radius_for(p, radii), 0.0, min(half_size.x, half_size.y));
    let d = abs(p) - half_size + vec2<f32>(r, r);
    return length(max(d, vec2<f32>(0.0, 0.0))) - r + min(max(d.x, d.y), 0.0);
}

// Analytic coverage-based anti-aliasing for a rounded-rect `Quad`'s fill and
// (if present) stroke (#496, and #502 review round 2 for the combined
// fill+stroke case below). `px` is the feather width, in `local_pos` units,
// each fragment entry point measures via `fwidth` before calling in — at
// device pixel ratio 1 that's ~1 (matching `image.wgsl`'s fixed one-unit
// feather for `Primitive::Image`), but it shrinks at a higher ratio the
// same way `fwidth`-driven AA elsewhere in this crate (the Slug coverage
// lane) does, so a straight 1px border stays crisp on a Retina/HiDPI target
// instead of softening into multiple partial-coverage rows. `aa_mode < 0.5`
// (every triangle that isn't a rounded `Quad` fill/stroke edge) skips the
// SDF test entirely, returning `input.color` untouched — the fast, common
// case (plain triangulated text/icon/shadow triangles, and straight/
// zero-radius quad edges, none of which have a curved boundary to alias).
//
// A fill-plus-stroke `Quad` is deliberately ONE shape here, not a fill draw
// with a stroke draw on top: drawing them separately would each run their
// own outer-edge coverage test against the exact same contour (the
// border's outer edge always sits flush with the fill's own contour), so a
// pixel with (say) 50% coverage would get blended twice — once per draw —
// compounding to ~75% coverage instead of 50%, even when fill and stroke
// are the same color. So `aa_mode == 2.0` computes ONE outer-edge coverage
// value (`coverage` below, identical to the fill-only case) and only
// chooses *which* color — fill or stroke — contributes at each fragment,
// by comparing the same outer SDF against `stroke_width`: since
// `rounded_box_sdf_corners` is a true signed distance function, offsetting
// its own level set inward by `stroke_width` (`d + stroke_width`) is
// exactly the stroke's inner boundary — no separate inner-SDF call needed
// to locate it. A `stroke_width` big enough to swallow the whole shape
// still needs an explicit floor, though (`min_half - input.stroke_width`
// below): along an even-sized axis, the exact center line sits precisely
// on that inner level set (`d + stroke_width == 0`, i.e. `t == 0.5`), which
// would otherwise blend fill and stroke 50/50 edge-to-edge there instead of
// degenerating to solid stroke color — the same collapsed-hole seam #141
// Codex round 2 already fixed once for the (then-separate) stroke ring.
// The fill/stroke color choice is blended in premultiplied-alpha space
// (`*_pm`) so a transparent fill (a border-only `Quad`) or a
// semi-transparent stroke still composites correctly across the
// transition, rather than leaking an invisible layer's own RGB.
fn quad_color(input: VertexOutput, px: f32) -> vec4<f32> {
    if (input.aa_mode < 0.5) {
        return input.color;
    }
    let half_size = input.rect_size * 0.5;
    let p = input.local_pos - half_size;
    let d = rounded_box_sdf_corners(p, half_size, input.corner_radii);
    let coverage = clamp(0.5 - d / px, 0.0, 1.0);

    let fill = input.color;
    if (input.aa_mode < 1.5) {
        return vec4<f32>(fill.rgb, fill.a * coverage);
    }

    let stroke = input.stroke_color;
    var t = clamp(0.5 + (d + input.stroke_width) / px, 0.0, 1.0);
    let min_half = min(half_size.x, half_size.y);
    if (input.stroke_width >= min_half - 1e-4) {
        t = 1.0;
    }
    let fill_pm = vec4<f32>(fill.rgb * fill.a, fill.a);
    let stroke_pm = vec4<f32>(stroke.rgb * stroke.a, stroke.a);
    // Stroke-over-fill, in premultiplied space: `top_pm + bottom_pm * (1 -
    // top.a)`.
    let composed_pm = stroke_pm + fill_pm * (1.0 - stroke.a);
    let mixed_pm = mix(fill_pm, composed_pm, t);
    let out_a = mixed_pm.a;
    let out_rgb = mixed_pm.rgb / max(out_a, 1e-4);
    return vec4<f32>(out_rgb, out_a * coverage);
}

@fragment
fn fs_ui_triangles(input: VertexOutput) -> @location(0) vec4<f32> {
    // `fwidth` must run unconditionally, before any branch on its result —
    // naga's uniformity analysis rejects a derivative call that isn't on
    // every invocation's control-flow path.
    let fw = fwidth(input.local_pos);
    let px = max(0.5 * (fw.x + fw.y), 1e-4);
    let c = quad_color(input, px);
    return vec4<f32>(c.rgb, c.a * input.opacity);
}

// linear -> sRGB OETF, matching `present.wgsl`'s `linear_to_srgb` and
// `types::linear_to_srgb` component-wise.
// Mirrors mikui_color::linear_to_srgb (crates/color/src/srgb.rs); pinned by `wgsl_transfer_copies_match_mikui_color` and `wgsl_transfer_copies_agree_with_mikui_color_on_the_gpu` (crates/graphics/src/render/colour_transfer_pin.rs).
fn linear_to_srgb(c: vec3<f32>) -> vec3<f32> {
    let cutoff = c <= vec3<f32>(0.0031308);
    let lo = c * 12.92;
    let hi = 1.055 * pow(c, vec3<f32>(1.0 / 2.4)) - 0.055;
    return select(hi, lo, cutoff);
}

// Host-embedded direct-draw entry point (#175): `input.color` is already
// linear (the same `gui_vertices` output `fs_ui_triangles` passes through
// unchanged), but this draw writes straight into the host's target with no
// present pass to apply the OETF afterward. Used only when the host's target
// format has no automatic sRGB encode on write (a plain UNORM format) — see
// `render::embedded::EmbeddedRenderer`. Note alpha blending then composites in
// gamma space rather than `fs_ui_triangles`'s physically-linear blend, a
// known Phase 1 simplification for that one target-format case (most hosts
// present through an sRGB-format view, where `fs_ui_triangles` is used
// instead and blending stays linear).
@fragment
fn fs_ui_triangles_encode_srgb(input: VertexOutput) -> @location(0) vec4<f32> {
    let fw = fwidth(input.local_pos);
    let px = max(0.5 * (fw.x + fw.y), 1e-4);
    let c = quad_color(input, px);
    return vec4<f32>(linear_to_srgb(c.rgb), c.a * input.opacity);
}

// #511: a `ScrollArea`'s content clip, rounded to match its own #505
// border — up to two independently-active `PushClipRounded` scopes (see
// `render::ClipMask`'s own doc for why two, and for why the CPU side
// already resolved `entries`/`radii` to physical pixels before this
// uniform is uploaded, same space `clip_position` is already in). Only
// the two entry points below read this binding — `fs_ui_triangles`/
// `fs_ui_triangles_encode_srgb` above are untouched, so every pipeline
// that still selects one of *those* (the ~15 standalone pipeline/shader
// unit tests elsewhere in this crate, none of which exercise `ScrollArea`
// clipping) keeps its existing `bind_group_layouts: &[]` pipeline layout
// unchanged — naga's per-entry-point reachability means a `@group`/
// `@binding` declared here but never referenced by a given draw's
// selected entry point imposes no layout requirement on that draw.
struct ClipMaskEntry {
    center: vec2<f32>,
    half_size: vec2<f32>,
    radii: vec4<f32>,
};

// #511 second review round: a storage buffer, not a uniform one — `len`
// active entries, no fixed cap (previously 2, silently dropping the
// outermost once a third rounded clip nested inside two already-active
// ones; see `render::ClipMask`'s own doc for the reproduction). WGSL
// requires a runtime-sized array to be a storage-buffer struct's *last*
// member, so `len`/`dpr_x`/`dpr_y`/`pad0` come first here, unlike the
// trailing `len`/pad fields the old fixed-capacity uniform-buffer layout
// used. `dpr_x`/`dpr_y` (bug 2): every entry's own `center`/`half_size`/
// `radii` are in *logical* pixels (`render::apply_clip_mask_primitive`'s
// own `node_scale` only, no DPR baked in) — `clip_mask_coverage` divides
// `frag_pos` by these once, per draw, to re-enter that same logical
// space before testing against them, the same way `quad_color`'s own
// circular-radius SDF test never leaves logical `local_pos` units. A
// single scalar DPR (or `dpr_x.min(dpr_y)`, this struct's prior bug)
// baked into a *physical*-space radius instead would collapse an
// anisotropically-scaled (`dpr_x != dpr_y`) circular logical radius into
// a smaller circular physical one, rather than the true elliptical
// physical footprint.
struct ClipMask {
    len: u32,
    dpr_x: f32,
    dpr_y: f32,
    pad0: u32,
    entries: array<ClipMaskEntry>,
};

@group(0) @binding(0) var<storage, read> clip_mask: ClipMask;

// The combined coverage of every active rounded-clip entry at `frag_pos`
// (physical pixels, `@builtin(position).xy`'s own space): `1.0` fully
// inside every entry's own rounded rect, ramping to `0.0` just outside
// the *tightest* one, over roughly one physical pixel — the same
// analytic coverage ramp `quad_color` already uses for a `Quad`'s own
// border, not a hard discard, so the clip boundary anti-aliases to match
// it instead of staircasing against it (#511 review: a hard cut here
// was tried and rejected — see this function's own history). `max` over
// each active entry's signed distance is the standard SDF-intersection
// approximation: exactly correct for whether `frag_pos` sits inside
// every entry (negative iff inside all of them), merely approximate in
// how two different entries' boundaries blend into one ramp exactly at a
// corner where both are simultaneously binding — immaterial at the one
// device pixel this ramp spans. `len == 0` (no active rounded clip, the
// overwhelming majority of draws) short-circuits to full coverage with
// no loop, and no `dpr_x`/`dpr_y` division, at all.
fn clip_mask_coverage(frag_pos: vec2<f32>) -> f32 {
    if (clip_mask.len == 0u) {
        return 1.0;
    }
    let dpr = vec2<f32>(clip_mask.dpr_x, clip_mask.dpr_y);
    let p = frag_pos / dpr;
    var max_d = -1e9;
    for (var i = 0u; i < clip_mask.len; i = i + 1u) {
        let e = clip_mask.entries[i];
        let d = rounded_box_sdf_corners(p - e.center, e.half_size, e.radii);
        max_d = max(max_d, d);
    }
    // The ramp width in *logical* units that spans ~1 physical pixel —
    // the per-axis average, matching `quad_color`'s own `fwidth`-based
    // feather average.
    let px = 0.5 * (1.0 / dpr.x + 1.0 / dpr.y);
    return clamp(0.5 - max_d / px, 0.0, 1.0);
}

@fragment
fn fs_ui_triangles_clip_masked(input: VertexOutput) -> @location(0) vec4<f32> {
    let fw = fwidth(input.local_pos);
    let px = max(0.5 * (fw.x + fw.y), 1e-4);
    let c = quad_color(input, px);
    let mask_coverage = clip_mask_coverage(input.clip_position.xy);
    return vec4<f32>(c.rgb, c.a * input.opacity * mask_coverage);
}

@fragment
fn fs_ui_triangles_clip_masked_encode_srgb(input: VertexOutput) -> @location(0) vec4<f32> {
    let fw = fwidth(input.local_pos);
    let px = max(0.5 * (fw.x + fw.y), 1e-4);
    let c = quad_color(input, px);
    let mask_coverage = clip_mask_coverage(input.clip_position.xy);
    return vec4<f32>(linear_to_srgb(c.rgb), c.a * input.opacity * mask_coverage);
}
