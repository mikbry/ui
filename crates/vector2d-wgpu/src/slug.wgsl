// Slug glyph coverage pipeline (#66, #157 Phase 1).
//
// One dilated quad is drawn per glyph instance. The fragment shader maps each
// covered pixel back into the glyph's font-unit space (y-up), selects the
// horizontal band the sample row falls in *and* the vertical band the sample
// column falls in, and accumulates anti-aliased coverage by casting one
// horizontal ray and one vertical ray through those bands' quadratic curve
// records. This honours the #65 / mikui-vector band contract: band
// membership and ordering are consumed as produced, never recomputed.
//
// The dual-ray weighted-coverage combination (root eligibility via the
// `0x2e74` code, the two solved-poly helpers, and the weighted H/V
// combination in `calc_coverage`) is a from-scratch WGSL implementation of
// the published Slug algorithm (Lengyel, JCGT 6:2), independently structured
// to mikui's own storage-buffer curve/band records rather than the upstream
// texture layout. It copies no upstream source.
//
// `calc_coverage` always computes the reference algorithm's non-zero
// winding accumulation first; `Glyph.fill_rule` (#304) then decides whether
// that raw accumulation is read as non-zero (`abs()` + clamp, unchanged from
// the original algorithm) or folded through `fill_rule_fold` into an
// even-odd (parity) coverage instead. The curve/band records and every root
// solve are identical either way — only this final read differs.

struct Viewport {
    // Logical-pixel viewport the quads are projected against.
    size: vec2<f32>,
    glyph_start: u32, // One vec4 when the uniform prefixes frame_words, zero otherwise.
    _pad: u32,
};

// A quadratic curve record `(p0, p1, p2)` in font units, y-up. A straight line
// arrives with the duplicated-endpoint sentinel `p1 == p2` (see mikui-vector).
struct Curve {
    p0: vec2<f32>,
    p1: vec2<f32>,
    p2: vec2<f32>,
};

// One horizontal band: its y-range plus a slice into the per-glyph curve-index
// stream. `first_curve` is relative to the glyph's index base.
struct Band {
    lower: f32,
    upper: f32,
    first_curve: u32,
    curve_count: u32,
};

// Per-glyph instance: the dilated screen quad, the font→screen placement, the
// fill colour, and the offsets that locate this glyph's slices inside the
// shared curve / band / index buffers. `band_base`/`band_count`/`index_base`
// address the horizontal (row) bands; `vband_base`/`vband_count`/`vindex_base`
// address the vertical (column) bands appended right after them in the same
// `bands`/`indices` buffers. `bounds_min`/`bounds_max` are the glyph's own
// font-unit ink bounds (not the dilated quad) — the band-selection index is
// computed from these, matching the Slug reference's clamped
// `band_transform` lookup rather than a containment scan, so AA coverage
// stays correct for samples in the dilation margin just outside the bounds.
struct Glyph {
    color: vec4<f32>,
    quad_min: vec2<f32>,
    quad_max: vec2<f32>,
    origin_px: vec2<f32>,
    // params.x = pixels per font unit (placement scale; no longer the AA
    // width — see `fs_slug`'s `fwidth`-derived `pixels_per_em`).
    params: vec2<f32>,
    curve_base: u32,
    band_base: u32,
    band_count: u32,
    index_base: u32,
    bounds_min: vec2<f32>,
    bounds_max: vec2<f32>,
    vband_base: u32,
    vband_count: u32,
    vindex_base: u32,
    // Winding rule this instance's coverage is read under (#304): bit 0 is
    // `0u` for non-zero, `1u` for even-odd (see `calc_coverage`). Bit 1
    // (`TEXT_COVERAGE_FLAG`) marks a text glyph: only the `fs_slug_text*`
    // entry points read it.
    fill_rule: u32,
    // One-based offset of the gradient record, or zero for solid.
    gradient_base: u32,
    paint_in_indices: u32,
    border_glyph: u32,
    opacity: f32,
};

@group(0) @binding(0) var<uniform> viewport: Viewport;
@group(0) @binding(1) var<storage, read> curves: array<Curve>;
@group(0) @binding(2) var<storage, read> bands: array<Band>;
@group(0) @binding(3) var<storage, read> indices: array<u32>;
// Seven vec4s per Glyph (including coverage-only borders), then gradient words. Sharing this binding keeps
// the storage-binding count unchanged for the clip-masked pipeline.
@group(0) @binding(4) var<storage, read> frame_words: array<vec4<u32>>;

fn load_glyph(index: u32) -> Glyph {
    let base = viewport.glyph_start + index * 7u;
    let quad = bitcast<vec4<f32>>(frame_words[base + 1u]);
    let placement = bitcast<vec4<f32>>(frame_words[base + 2u]);
    let horizontal = frame_words[base + 3u];
    let bounds = bitcast<vec4<f32>>(frame_words[base + 4u]);
    let vertical = frame_words[base + 5u];
    let paint = frame_words[base + 6u];
    return Glyph(
        bitcast<vec4<f32>>(frame_words[base]), quad.xy, quad.zw,
        placement.xy, placement.zw, horizontal.x, horizontal.y, horizontal.z, horizontal.w,
        bounds.xy, bounds.zw, vertical.x, vertical.y, vertical.z, vertical.w,
        paint.x, paint.y, paint.z, bitcast<f32>(paint.w),
    );
}

struct VsOut {
    @builtin(position) pos: vec4<f32>,
    @location(0) font_pos: vec2<f32>,
    @location(1) @interpolate(flat) glyph_index: u32,
};

@vertex
fn vs_slug(@builtin(vertex_index) vi: u32, @builtin(instance_index) ii: u32) -> VsOut {
    let g = load_glyph(ii);
    // Two-triangle quad corners in unit space.
    var corners = array<vec2<f32>, 6>(
        vec2<f32>(0.0, 0.0), vec2<f32>(1.0, 0.0), vec2<f32>(1.0, 1.0),
        vec2<f32>(0.0, 0.0), vec2<f32>(1.0, 1.0), vec2<f32>(0.0, 1.0),
    );
    let unit = corners[vi];
    let px = mix(g.quad_min, g.quad_max, unit);
    let scale = max(g.params.x, 1e-6);
    // #267: clockwise-positive rotation (radians) about `origin_px`, applied
    // on top of the uniform placement scale — `0.0` for the glyph lane's
    // overwhelming common case, in which this collapses to exactly the
    // pre-#267 axis-aligned inverse below (`cos = 1`, `sin = 0`).
    let theta = g.params.y;
    let ct = cos(theta);
    let st = sin(theta);
    let rel = px - g.origin_px;
    // Screen-pixel → font-unit (y-up). Inverse of the CPU placement that put
    // the (possibly rotated) dilated quad on screen — see `pack`'s own
    // forward corner formula, which this undoes exactly.
    let font_x = (ct * rel.x + st * rel.y) / scale;
    let font_y = (st * rel.x - ct * rel.y) / scale;
    let ndc = vec2<f32>(
        px.x / max(viewport.size.x, 1.0) * 2.0 - 1.0,
        1.0 - px.y / max(viewport.size.y, 1.0) * 2.0,
    );
    var out: VsOut;
    out.pos = vec4<f32>(ndc, 0.0, 1.0);
    out.font_pos = vec2<f32>(font_x, font_y);
    out.glyph_index = ii;
    return out;
}

// Root-eligibility code for a quadratic's three y-relative (or x-relative)
// control-point values `(y1, y2, y3)` — which of the curve's two roots
// actually cross the ray and with what sign, encoded via the sign bits of the
// three values folded into a 3-bit lookup into the constant `0x2e74`. This is
// the standard robust replacement for a `t in [0, 1)` range test: it decides
// root validity from the endpoints' signs rather than the (numerically
// fragile, near a tangent root) solved `t` itself. Bit 0 of the returned code
// means "first root contributes"; bit 1 (tested via `code > 1u`) means
// "second root contributes".
fn calc_root_code(y1: f32, y2: f32, y3: f32) -> u32 {
    let i1 = bitcast<u32>(y1) >> 31u;
    let i2 = bitcast<u32>(y2) >> 30u;
    let i3 = bitcast<u32>(y3) >> 29u;
    var shift = (i2 & 2u) | (i1 & ~2u);
    shift = (i3 & 4u) | (shift & ~4u);
    return (0x2e74u >> shift) & 0x0101u;
}

// Solve the quadratic `a.y * t^2 - 2*b.y * t + rel0.y = 0` for its two roots
// and evaluate the curve's x-coordinate at each, for a horizontal ray (the
// curve's control points are `rel0`/`rel1`/`rel2`, already relative to the
// sample). Falls back to the linear crossing when the curve is near-flat in
// y (`|a.y|` below the threshold), matching the quadratic and linear cases at
// their boundary.
fn solve_horiz_poly(rel0: vec2<f32>, rel1: vec2<f32>, rel2: vec2<f32>) -> vec2<f32> {
    let a = rel0 - rel1 * 2.0 + rel2;
    let b = rel0 - rel1;
    let ra = 1.0 / a.y;
    let rb = 0.5 / b.y;
    let d = sqrt(max(b.y * b.y - a.y * rel0.y, 0.0));
    var t1 = (b.y - d) * ra;
    var t2 = (b.y + d) * ra;
    if (abs(a.y) < 1.0 / 65536.0) {
        t1 = rel0.y * rb;
        t2 = t1;
    }
    return vec2<f32>(
        (a.x * t1 - b.x * 2.0) * t1 + rel0.x,
        (a.x * t2 - b.x * 2.0) * t2 + rel0.x,
    );
}

// Axis-transposed counterpart of `solve_horiz_poly` for a vertical ray: solves
// in x and evaluates y.
fn solve_vert_poly(rel0: vec2<f32>, rel1: vec2<f32>, rel2: vec2<f32>) -> vec2<f32> {
    let a = rel0 - rel1 * 2.0 + rel2;
    let b = rel0 - rel1;
    let ra = 1.0 / a.x;
    let rb = 0.5 / b.x;
    let d = sqrt(max(b.x * b.x - a.x * rel0.x, 0.0));
    var t1 = (b.x - d) * ra;
    var t2 = (b.x + d) * ra;
    if (abs(a.x) < 1.0 / 65536.0) {
        t1 = rel0.x * rb;
        t2 = t1;
    }
    return vec2<f32>(
        (a.y * t1 - b.y * 2.0) * t1 + rel0.y,
        (a.y * t2 - b.y * 2.0) * t2 + rel0.y,
    );
}

// Weighted combination of the two axis coverages (JCGT §4.2): the two rays'
// coverage is blended by a per-axis weight (the crossing's closeness to the
// sample, `1 - 2*|distance|` clamped) so the axis whose ray crosses closer to
// the true edge dominates; `min(|xcov|, |ycov|)` is a coverage floor so a
// sample deep inside the ink (both rays saturated near 1) is never darkened
// by weighting noise. The weighted value is a raw non-zero-winding
// accumulation — two same-winding overlapping contours (e.g. the ratified
// `plus` fixture's two crossing bars) legitimately reach magnitude > 1 at
// their intersection — so the final `[0, 1]` clamp is applied here, matching
// the reference adapter's `calc_coverage` (which clamps internally, not at
// its call site): the accumulator, not the final alpha, is what is allowed to
// exceed the unit range.
// Even-odd coverage fold (#304): maps a continuous winding-number
// accumulation `w` to the even-odd analytic coverage via the period-2
// triangle wave `1 - |1 - 2*fract(w/2)|`: 0 at even integers (including 0),
// 1 at odd integers, linear between. WGSL's `fract` is `w - floor(w)`, so
// this is already symmetric for negative `w` with no separate `abs()`
// (fold(-1.5) == fold(1.5) == 0.5).
fn fill_rule_fold(w: f32) -> f32 {
    return 1.0 - abs(1.0 - fract(w * 0.5) * 2.0);
}

// `fill_rule` (0u non-zero, 1u even-odd, #304) decides how the raw winding
// accumulation above is read into a coverage: non-zero takes `abs()` of the
// blended value and of the per-axis floor, exactly as this always did;
// even-odd instead folds each through `fill_rule_fold`, including the
// floor's two operands independently, so a sample deep inside a
// same-winding overlap (magnitude 2, e.g. two nested same-winding contours)
// folds to 0 (a hole) on both axes and is never pulled back to 1 by the
// floor meant to protect genuinely-filled deep-interior samples from
// blend-weight noise.
fn calc_coverage(xcov: f32, ycov: f32, xwgt: f32, ywgt: f32, fill_rule: u32) -> f32 {
    let blended = (xcov * xwgt + ycov * ywgt) / max(xwgt + ywgt, 1.0 / 65536.0);
    var blend_cov: f32;
    var floor_cov: f32;
    if ((fill_rule & 1u) == 1u) {
        blend_cov = fill_rule_fold(blended);
        floor_cov = min(fill_rule_fold(xcov), fill_rule_fold(ycov));
    } else {
        blend_cov = abs(blended);
        floor_cov = min(abs(xcov), abs(ycov));
    }
    return clamp(max(blend_cov, floor_cov), 0.0, 1.0);
}

// Per-axis accumulated coverage plus the combined, already-clamped value.
struct Coverage {
    xcov: f32,
    ycov: f32,
    value: f32,
};

// Cast one horizontal ray and one vertical ray through `g`'s band tables at
// `sample` (font units, y-up) and return the combined coverage. The band for
// each axis is the clamped index derived from the glyph's own
// font-unit bounds (matching the Slug reference's `band_transform`), not a
// containment scan, so a sample in the dilation margin just outside the exact
// bounds still finds the outermost band and its curves. Within a band, curves
// are ordered (by #65's CPU encoder) by descending cross-axis extremum, so
// the `pixels_per_em`-scaled early-out `break` is valid once a curve's
// nearest extent is more than half a pixel past the sample.
fn slug_coverage(g: Glyph, sample: vec2<f32>, pixels_per_em: vec2<f32>) -> Coverage {
    var xcov = 0.0;
    var xwgt = 0.0;
    let h_span = max(g.bounds_max.y - g.bounds_min.y, 1e-6);
    let h_count = max(g.band_count, 1u);
    let h_idx = u32(clamp(floor((sample.y - g.bounds_min.y) / h_span * f32(h_count)), 0.0, f32(h_count) - 1.0));
    let hband = bands[g.band_base + h_idx];
    var hi = 0u;
    loop {
        if (hi >= hband.curve_count) {
            break;
        }
        let ci = indices[g.index_base + hband.first_curve + hi];
        let c = curves[g.curve_base + ci];
        let rel0 = c.p0 - sample;
        let rel1 = c.p1 - sample;
        let rel2 = c.p2 - sample;
        if (max(max(rel0.x, rel1.x), rel2.x) * pixels_per_em.x < -0.5) {
            break;
        }
        let code = calc_root_code(rel0.y, rel1.y, rel2.y);
        if (code != 0u) {
            let r = solve_horiz_poly(rel0, rel1, rel2) * pixels_per_em.x;
            if ((code & 1u) != 0u) {
                xcov = xcov + clamp(r.x + 0.5, 0.0, 1.0);
                xwgt = max(xwgt, clamp(1.0 - abs(r.x) * 2.0, 0.0, 1.0));
            }
            if (code > 1u) {
                xcov = xcov - clamp(r.y + 0.5, 0.0, 1.0);
                xwgt = max(xwgt, clamp(1.0 - abs(r.y) * 2.0, 0.0, 1.0));
            }
        }
        hi = hi + 1u;
    }

    var ycov = 0.0;
    var ywgt = 0.0;
    let v_span = max(g.bounds_max.x - g.bounds_min.x, 1e-6);
    let v_count = max(g.vband_count, 1u);
    let v_idx = u32(clamp(floor((sample.x - g.bounds_min.x) / v_span * f32(v_count)), 0.0, f32(v_count) - 1.0));
    let vband = bands[g.vband_base + v_idx];
    var vi = 0u;
    loop {
        if (vi >= vband.curve_count) {
            break;
        }
        let ci = indices[g.vindex_base + vband.first_curve + vi];
        let c = curves[g.curve_base + ci];
        let rel0 = c.p0 - sample;
        let rel1 = c.p1 - sample;
        let rel2 = c.p2 - sample;
        if (max(max(rel0.y, rel1.y), rel2.y) * pixels_per_em.y < -0.5) {
            break;
        }
        let code = calc_root_code(rel0.x, rel1.x, rel2.x);
        if (code != 0u) {
            let r = solve_vert_poly(rel0, rel1, rel2) * pixels_per_em.y;
            if ((code & 1u) != 0u) {
                ycov = ycov - clamp(r.x + 0.5, 0.0, 1.0);
                ywgt = max(ywgt, clamp(1.0 - abs(r.x) * 2.0, 0.0, 1.0));
            }
            if (code > 1u) {
                ycov = ycov + clamp(r.y + 0.5, 0.0, 1.0);
                ywgt = max(ywgt, clamp(1.0 - abs(r.y) * 2.0, 0.0, 1.0));
            }
        }
        vi = vi + 1u;
    }

    var result: Coverage;
    result.xcov = xcov;
    result.ycov = ycov;
    result.value = calc_coverage(xcov, ycov, xwgt, ywgt, g.fill_rule);
    return result;
}

fn paint_bits(in_indices: bool, index: u32) -> u32 {
    if (in_indices) {
        return indices[index];
    }
    return frame_words[index / 4u][index % 4u];
}

fn paint_word(in_indices: bool, index: u32) -> f32 {
    return bitcast<f32>(paint_bits(in_indices, index));
}

fn paint_row(in_indices: bool, index: u32) -> vec3<f32> {
    return vec3<f32>(paint_word(in_indices, index), paint_word(in_indices, index + 1u), paint_word(in_indices, index + 2u));
}

fn stop_color(in_indices: bool, index: u32) -> vec4<f32> {
    return vec4<f32>(paint_row(in_indices, index + 1u), paint_word(in_indices, index + 4u));
}

// Mirrors mikui_color::srgb_to_linear (crates/color/src/srgb.rs); pinned by `wgsl_transfer_copies_match_mikui_color` (crates/vector2d-wgpu/tests/colour_transfer_pin.rs) and `wgsl_transfer_copies_agree_with_mikui_color_on_the_gpu` (crates/graphics/src/render/colour_transfer_pin.rs).
fn srgb_to_linear(c: vec3<f32>) -> vec3<f32> {
    return select(pow((c + 0.055) / 1.055, vec3<f32>(2.4)), c / 12.92, c <= vec3<f32>(0.04045));
}

// Text coverage on a linear-light blend. Mirrors
// mikui_color::text_coverage_for_linear_blend (crates/color/src/text_coverage.rs);
// pinned by `wgsl_text_coverage_matches_mikui_color` (crates/vector2d-wgpu/tests/text_coverage_pin.rs).
const TEXT_COVERAGE_FLAG: u32 = 2u;
const TEXT_COVERAGE_LIGHT_BACKDROP: f32 = 1.0;
const TEXT_COVERAGE_DARK_BACKDROP: f32 = 0.09;
const TEXT_COVERAGE_POLARITY_EDGE_LOW: f32 = 0.47;
const TEXT_COVERAGE_POLARITY_EDGE_HIGH: f32 = 0.57;
const TEXT_COVERAGE_MIN_SPREAD: f32 = 1e-7;

fn text_coverage_curve(coverage: f32, text_linear_rgb: vec3<f32>) -> f32 {
    if (coverage <= 0.0 || coverage >= 1.0) {
        return coverage;
    }
    let lightness = vec3<f32>(0.2126, 0.7152, 0.0722);
    let luminance = dot(text_linear_rgb, lightness);
    let encoded = linear_to_srgb(vec3<f32>(luminance)).x;
    let polarity = smoothstep(TEXT_COVERAGE_POLARITY_EDGE_LOW, TEXT_COVERAGE_POLARITY_EDGE_HIGH, encoded);
    let backdrop = mix(TEXT_COVERAGE_LIGHT_BACKDROP, TEXT_COVERAGE_DARK_BACKDROP, polarity);
    let backdrop_linear = srgb_to_linear(vec3<f32>(backdrop)).x;
    let span = text_linear_rgb - vec3<f32>(backdrop_linear);
    let weighted = lightness * lightness * span;
    let spread = dot(weighted, span);
    if (spread <= TEXT_COVERAGE_MIN_SPREAD) {
        return coverage;
    }
    let target_linear = srgb_to_linear(mix(vec3<f32>(backdrop), linear_to_srgb(text_linear_rgb), coverage));
    return clamp(dot(weighted, target_linear - vec3<f32>(backdrop_linear)) / spread, 0.0, 1.0);
}

fn gradient_stops(in_indices: bool, base: u32, count: u32, t: f32) -> vec4<f32> {
    // Find the first stop strictly above t. At a shared offset the last
    // authored stop takes effect, allowing hard transitions.
    var low = 0u;
    var high = count;
    while (low < high) {
        let mid = low + (high - low) / 2u;
        if (t < paint_word(in_indices, base + mid * 5u)) {
            high = mid;
        } else {
            low = mid + 1u;
        }
    }
    if (low == 0u) {
        return stop_color(in_indices, base);
    }
    let left = base + (low - 1u) * 5u;
    if (low == count) {
        return stop_color(in_indices, left);
    }
    let right = left + 5u;
    let weight = (t - paint_word(in_indices, left)) / (paint_word(in_indices, right) - paint_word(in_indices, left));
    return mix(stop_color(in_indices, left), stop_color(in_indices, right), weight);
}

fn slug_paint(g: Glyph, sample: vec2<f32>) -> vec4<f32> {
    if (g.gradient_base == 0u) {
        return g.color;
    }
    let in_indices = g.paint_in_indices != 0u;
    let base = g.gradient_base - 1u;
    let p = vec3<f32>(sample, 1.0);
    var t = dot(paint_row(in_indices, base + 2u), p);
    if (paint_bits(in_indices, base) != 0u) {
        t = length(vec2<f32>(t, dot(paint_row(in_indices, base + 5u), p)));
    }
    // SVG's default interpolation is sRGB. Convert RGB after sampling so
    // blend sees the same linear, straight-alpha color as the solid path.
    let rgba = gradient_stops(in_indices, base + 8u, paint_bits(in_indices, base + 1u), t);
    return vec4<f32>(srgb_to_linear(rgba.rgb), rgba.a);
}

// `text_curve` is true only for the `fs_slug_text*` entry points, which draw
// into a target that blends in linear light. A glyph marked
// `TEXT_COVERAGE_FLAG` then has its coverage reshaped by
// `text_coverage_curve`; vector paths, icons and shapes never carry the flag.
// The curve takes coverage and the colour's alpha as one: a browser blends their
// product, so translucent text is right where a glyph covers a pixel whole too.
fn slug_color(g: Glyph, sample: vec2<f32>, text_curve: bool) -> vec4<f32> {
    let pixels_per_em = vec2<f32>(1.0) / max(fwidth(sample), vec2<f32>(1e-6));
    var outer = slug_coverage(g, sample, pixels_per_em).value;
    if (text_curve && (g.fill_rule & TEXT_COVERAGE_FLAG) != 0u) {
        return vec4<f32>(g.color.rgb, text_coverage_curve(outer * g.color.a, g.color.rgb));
    }
    if (outer <= 0.0) {
        return vec4<f32>(0.0);
    }
    if (g.border_glyph != 0u) {
        let border = load_glyph(g.border_glyph);
        // The annulus includes outer-edge coverage. Its covered area gets
        // stroke-over-fill; the rest of the outer path gets fill alone.
        let ring = min(slug_coverage(border, sample, pixels_per_em).value, outer);
        let fill_pm = vec4<f32>(g.color.rgb * g.color.a, g.color.a);
        let stroke_pm = vec4<f32>(border.color.rgb * border.color.a, border.color.a);
        let composed = fill_pm * outer + (stroke_pm - fill_pm * stroke_pm.a) * ring;
        return vec4<f32>(composed.rgb / max(composed.a, 1e-4), composed.a * g.opacity);
    }
    let color = slug_paint(g, sample);
    return vec4<f32>(color.rgb, color.a * outer);
}

@fragment
fn fs_slug(in: VsOut) -> @location(0) vec4<f32> {
    let color = slug_color(load_glyph(in.glyph_index), in.font_pos, false);
    if (color.a <= 0.0) {
        discard;
    }
    return color;
}

// `fs_slug` for a target that blends in linear light, drawing text: the
// glyph's coverage takes `text_coverage_curve`.
@fragment
fn fs_slug_text(in: VsOut) -> @location(0) vec4<f32> {
    let color = slug_color(load_glyph(in.glyph_index), in.font_pos, true);
    if (color.a <= 0.0) {
        discard;
    }
    return color;
}

// linear -> sRGB OETF, matching `mikui-graphics`'s `ui_triangles.wgsl` function of
// the same name and `present.wgsl`'s `linear_to_srgb`.
// Mirrors mikui_color::linear_to_srgb (crates/color/src/srgb.rs); pinned by `wgsl_transfer_copies_match_mikui_color` (crates/vector2d-wgpu/tests/colour_transfer_pin.rs) and `wgsl_transfer_copies_agree_with_mikui_color_on_the_gpu` (crates/graphics/src/render/colour_transfer_pin.rs).
fn linear_to_srgb(c: vec3<f32>) -> vec3<f32> {
    let cutoff = c <= vec3<f32>(0.0031308);
    let lo = c * 12.92;
    let hi = 1.055 * pow(c, vec3<f32>(1.0 / 2.4)) - 0.055;
    return select(hi, lo, cutoff);
}

// Host-embedded direct-draw entry point (#234), mirroring `mikui-graphics`'s
// `ui_triangles.wgsl` `fs_ui_triangles_encode_srgb`: `g.color` is already
// linear (every Slug glyph / vector path color is linearized at the
// `mikui-graphics` render boundary before upload, same as the UI triangle lane),
// but this draw writes straight into the host's target with no present pass
// to apply the OETF afterward. Used only when the host's target format has
// no automatic sRGB encode on write — see
// `mikui_graphics::render::embedded::EmbeddedColorSpace::EncodedUnorm`.
@fragment
fn fs_slug_encode_srgb(in: VsOut) -> @location(0) vec4<f32> {
    let color = slug_color(load_glyph(in.glyph_index), in.font_pos, false);
    if (color.a <= 0.0) {
        discard;
    }
    return vec4<f32>(linear_to_srgb(color.rgb), color.a);
}

// #511 (mikui-graphics): a `ScrollArea`'s rounded content clip, applied to
// Slug glyphs and vector paths too — this pipeline's one other consumer
// lane besides the bitmap-text/triangle lanes `ui_triangles.wgsl` already
// covers. Same `ClipMask`/`ClipMaskEntry` shape (duplicated per-shader-
// file, no WGSL cross-module include) and `max`-over-entries analytic
// coverage ramp as that file's own `clip_mask_coverage` — see its doc for
// why a ramp, not a hard discard. Only the two `_clip_masked` entry
// points below read this binding — `fs_slug`/`fs_slug_encode_srgb`/
// `fs_slug_debug_coverage` above are untouched, so a pipeline still
// selecting one of those (every standalone GPU acceptance test in
// `mikui-graphics` that builds a `SlugAdapter` directly, none of which
// exercise `ScrollArea` clipping) keeps its original single-bind-group
// layout, unchanged.
struct ClipMaskEntry {
    center: vec2<f32>,
    half_size: vec2<f32>,
    radii: vec4<f32>,
};

// #511 second review round: see `mikui-graphics`'s `ui_triangles.wgsl` for
// why this is a storage buffer with a `len`/`dpr_x`/`dpr_y` header ahead
// of a runtime-sized `entries` tail (no fixed cap), rather than a
// fixed-capacity uniform buffer.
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

fn clip_mask_coverage(frag_pos: vec2<f32>) -> f32 {
    if (clip_mask.len == 0u) {
        return 1.0;
    }
    let dpr = vec2<f32>(clip_mask.dpr_x, clip_mask.dpr_y);
    let p = frag_pos / dpr;
    var max_d = -1e9;
    for (var i = 0u; i < clip_mask.len; i = i + 1u) {
        let e = clip_mask.entries[i];
        let d = clip_mask_sdf(p - e.center, e.half_size, e.radii);
        max_d = max(max_d, d);
    }
    let px = 0.5 * (1.0 / dpr.x + 1.0 / dpr.y);
    return clamp(0.5 - max_d / px, 0.0, 1.0);
}

@fragment
fn fs_slug_clip_masked(in: VsOut) -> @location(0) vec4<f32> {
    let color = slug_color(load_glyph(in.glyph_index), in.font_pos, false);
    let a = color.a * clip_mask_coverage(in.pos.xy);
    if (a <= 0.0) {
        discard;
    }
    return vec4<f32>(color.rgb, a);
}

@fragment
fn fs_slug_text_clip_masked(in: VsOut) -> @location(0) vec4<f32> {
    let color = slug_color(load_glyph(in.glyph_index), in.font_pos, true);
    let a = color.a * clip_mask_coverage(in.pos.xy);
    if (a <= 0.0) {
        discard;
    }
    return vec4<f32>(color.rgb, a);
}

@fragment
fn fs_slug_encode_srgb_clip_masked(in: VsOut) -> @location(0) vec4<f32> {
    let color = slug_color(load_glyph(in.glyph_index), in.font_pos, false);
    let a = color.a * clip_mask_coverage(in.pos.xy);
    if (a <= 0.0) {
        discard;
    }
    return vec4<f32>(linear_to_srgb(color.rgb), a);
}

// Debug entry point exposing the coverage the fragment shader computes just
// before it scales the fill colour's alpha (dame-rubric § Phase 1 "coverage
// bounded in pre-clamp float buffer" criterion): `x` is `calc_coverage`'s
// already-`[0, 1]`-clamped combined value (matching the reference adapter's
// own internally-clamped `calc_coverage`), `y`/`z` are the raw, genuinely
// unbounded per-axis winding accumulations — these can legitimately exceed
// `[-1, 1]` at a same-winding self-overlap (see `calc_coverage`'s doc comment)
// and are exposed here for that reason. Bind to a float target
// (e.g. `Rgba32Float`) to inspect — never sampled by the production pipeline.
@fragment
fn fs_slug_debug_coverage(in: VsOut) -> @location(0) vec4<f32> {
    let g = load_glyph(in.glyph_index);
    let pixels_per_em = vec2<f32>(1.0) / max(fwidth(in.font_pos), vec2<f32>(1e-6));
    let cov = slug_coverage(g, in.font_pos, pixels_per_em);
    return vec4<f32>(cov.value, cov.xcov, cov.ycov, 1.0);
}
