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
    // #496: the fields below feed `quad_coverage`'s per-fragment rounded-rect
    // SDF test. `local_pos` is the vertex's own pixel position relative to
    // the SDF reference box's origin (`gui_vertices`' convention — see that
    // function's doc comment); `rect_size`/`corner_radii`/`stroke_width` are
    // constant across a shape's own vertices. `aa_mode` selects the test:
    // `0.0` disables it (every triangle that isn't a rounded `Quad` fill/
    // stroke edge — text, icons, shadows, straight/zero-radius quad edges,
    // all always fully covered), `1.0` is fill, `2.0` is a stroke ring.
    @location(2) local_pos: vec2<f32>,
    @location(3) rect_size: vec2<f32>,
    @location(4) corner_radii: vec4<f32>,
    @location(5) stroke_width: f32,
    @location(6) aa_mode: f32,
};

struct VertexOutput {
    @builtin(position) clip_position: vec4<f32>,
    @location(0) color: vec4<f32>,
    @location(1) local_pos: vec2<f32>,
    @location(2) rect_size: vec2<f32>,
    @location(3) corner_radii: vec4<f32>,
    @location(4) stroke_width: f32,
    @location(5) aa_mode: f32,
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
    output.aa_mode = input.aa_mode;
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

// Analytic coverage-based anti-aliasing for a rounded-rect `Quad`'s fill or
// stroke edge (#496). `px` is the feather width, in `local_pos` units, each
// fragment entry point measures via `fwidth` before calling in — at device
// pixel ratio 1 that's ~1 (matching `image.wgsl`'s fixed one-unit feather
// for `Primitive::Image`), but it shrinks at a higher ratio the same way
// `fwidth`-driven AA elsewhere in this crate (the Slug coverage lane) does,
// so a straight 1px border stays crisp on a Retina/HiDPI target instead of
// softening into multiple partial-coverage rows. `aa_mode < 0.5` (every
// triangle that isn't a rounded `Quad` fill/stroke edge) skips the SDF test
// entirely, always fully covered — the fast, common case (plain
// triangulated text/icon/shadow triangles, and straight/zero-radius quad
// edges, none of which have a curved boundary to alias).
fn quad_coverage(input: VertexOutput, px: f32) -> f32 {
    if (input.aa_mode < 0.5) {
        return 1.0;
    }
    let half_size = input.rect_size * 0.5;
    let p = input.local_pos - half_size;
    var d = rounded_box_sdf_corners(p, half_size, input.corner_radii);
    if (input.aa_mode > 1.5) {
        // Stroke ring: `input.local_pos`/`rect_size`/`corner_radii` are the
        // quad's own *outer* contour — the same `d` a `Fill` at this shape
        // would compute — so the ring is this outer SDF minus an inner hole
        // inset by `stroke_width` on every side (radii reduced to match,
        // clamped to zero), mirroring `components::card`'s own
        // outer-minus-inner annulus construction (#141 Codex round 2)
        // rather than a precomputed centerline box: the ring's outer edge
        // is then always exactly the fill's own contour (never a
        // separately-clamped radius that could diverge from it at a large
        // `stroke_width`), and a `stroke_width` big enough to collapse the
        // inner hole degenerates to a solid fill instead of a dim seam at
        // the collapse point.
        let w = input.stroke_width;
        let inner_half_size = half_size - vec2<f32>(w, w);
        if (inner_half_size.x > 0.0 && inner_half_size.y > 0.0) {
            let inner_radii = max(input.corner_radii - vec4<f32>(w, w, w, w), vec4<f32>(0.0));
            let inner = rounded_box_sdf_corners(p, inner_half_size, inner_radii);
            d = max(d, -inner);
        }
    }
    return clamp(0.5 - d / px, 0.0, 1.0);
}

@fragment
fn fs_ui_triangles(input: VertexOutput) -> @location(0) vec4<f32> {
    // `fwidth` must run unconditionally, before any branch on its result —
    // naga's uniformity analysis rejects a derivative call that isn't on
    // every invocation's control-flow path.
    let fw = fwidth(input.local_pos);
    let px = max(0.5 * (fw.x + fw.y), 1e-4);
    let coverage = quad_coverage(input, px);
    return vec4<f32>(input.color.rgb, input.color.a * coverage);
}

// linear -> sRGB OETF, matching `present.wgsl`'s `linear_to_srgb` and
// `types::linear_to_srgb` component-wise.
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
    let coverage = quad_coverage(input, px);
    return vec4<f32>(linear_to_srgb(input.color.rgb), input.color.a * coverage);
}
