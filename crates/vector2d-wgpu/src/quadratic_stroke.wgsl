struct Uniforms {
    viewport: vec2f,
    radius: f32,
    aa: f32,
    min: vec2f,
    max: vec2f,
    color: vec4f,
}

struct Piece {
    start: vec2f,
    velocity: vec2f,
    acceleration: vec2f,
    min: vec2f,
    max: vec2f,
    cap_start: vec2f,
    cap_end: vec2f,
    tangent_start: vec2f,
    tangent_end: vec2f,
}

@group(0) @binding(0) var<uniform> uniforms: Uniforms;
@group(0) @binding(1) var<storage, read> pieces: array<Piece>;

struct Vertex {
    @builtin(position) position: vec4f,
    @location(0) point: vec2f,
}

@vertex
fn vs_stroke(@builtin(vertex_index) vertex: u32) -> Vertex {
    let corners = array(vec2f(0, 0), vec2f(1, 0), vec2f(0, 1),
                        vec2f(0, 1), vec2f(1, 0), vec2f(1, 1));
    let point = mix(uniforms.min, uniforms.max, corners[vertex]);
    return Vertex(vec4f(point / uniforms.viewport * vec2f(2, -2) + vec2f(-1, 1), 0, 1), point);
}

fn distance_sq(p: vec2f, v: vec2f, a: vec2f, t: f32) -> f32 {
    let offset = p + t * (v + t * a);
    return dot(offset, offset);
}

fn evaluate(k: vec4f, t: f32) -> f32 {
    return ((k.w * t + k.z) * t + k.y) * t + k.x;
}

fn distance_to_curve(point: vec2f, piece: Piece) -> f32 {
    let p = piece.start - point;
    let v = piece.velocity;
    let a = piece.acceleration;
    let acceleration_sq = dot(a, a);
    if acceleration_sq == 0.0 {
        return sqrt(distance_sq(p, v, a, clamp(-dot(p, v) / dot(v, v), 0.0, 1.0)));
    }

    // The implicit radius boundary is min_t |B(t) - point| = radius.
    // Interior extrema satisfy dot(B(t) - point, B'(t)) = 0. Split
    // that cubic at the roots of its quadratic derivative, then find
    // each negative-to-positive crossing on a monotone interval.
    let k = vec4f(dot(p, v), dot(v, v) + 2.0 * dot(p, a), 3.0 * dot(a, v), 2.0 * acceleration_sq);
    var cuts = vec4f(0, 1, 1, 1);
    let b = k.z;
    let c = 3.0 * k.w;
    let discriminant = b * b - c * k.y;
    if discriminant > 0.0 {
        // Compute the smaller-magnitude root via the product of roots.
        let q = -b - select(-1.0, 1.0, b >= 0.0) * sqrt(discriminant);
        let roots = vec2f(q / c, k.y / q);
        cuts.y = clamp(min(roots.x, roots.y), 0.0, 1.0);
        cuts.z = clamp(max(roots.x, roots.y), 0.0, 1.0);
    }
    var best = min(dot(p, p), distance_sq(p, v, a, 1.0));
    let tolerance = 0.004 * uniforms.aa / (length(v) + 2.0 * length(a));
    for (var i = 0u; i < 3u; i++) {
        var low = cuts[i];
        var high = cuts[i + 1u];
        if low >= high || evaluate(k, low) > 0.0 || evaluate(k, high) < 0.0 {
            continue;
        }
        for (var j = 0u; j < 24u && high - low > tolerance; j++) {
            let mid = 0.5 * (low + high);
            if evaluate(k, mid) < 0.0 {
                low = mid;
            } else {
                high = mid;
            }
        }
        best = min(best, distance_sq(p, v, a, 0.5 * (low + high)));
    }
    return sqrt(best);
}

fn coverage(point: vec2f) -> f32 {
    let aa = uniforms.aa;
    let radius = uniforms.radius;
    var ink = 0.0;
    for (var i = 0u; i < arrayLength(&pieces); i++) {
        let piece = pieces[i];
        if any(point < piece.min - aa) || any(point > piece.max + aa) {
            continue;
        }
        let d = distance_to_curve(point, piece);
        // Subtract the far edge of the filter for strokes thinner than a pixel.
        let strip = clamp(0.5 + (radius - d) / aa, 0.0, 1.0)
                  - clamp(0.5 + (-radius - d) / aa, 0.0, 1.0);
        var alpha = strip;
        if any(piece.tangent_start != vec2f(0)) {
            let cap = min(dot(point - piece.cap_start, piece.tangent_start),
                          dot(piece.cap_end - point, piece.tangent_end));
            alpha = min(strip, clamp(0.5 + cap / aa, 0.0, 1.0));
        }
        // Every piece contributes to a single coverage value. Overlaps at
        // joins, subdivisions, and crossing contours blend only once.
        ink = max(ink, alpha);
        if ink >= 1.0 {
            break;
        }
    }
    return ink;
}

@fragment
fn fs_stroke(in: Vertex) -> @location(0) vec4f {
    return vec4f(uniforms.color.rgb, uniforms.color.a * coverage(in.point));
}

@fragment
fn fs_stroke_srgb(in: Vertex) -> @location(0) vec4f {
    let c = uniforms.color.rgb;
    // Mirrors mikui_color::linear_to_srgb (inline, on `c`) (crates/color/src/srgb.rs); pinned by `wgsl_transfer_copies_match_mikui_color` (crates/vector2d-wgpu/tests/colour_transfer_pin.rs) and `wgsl_transfer_copies_agree_with_mikui_color_on_the_gpu` (crates/graphics/src/render/colour_transfer_pin.rs).
    let rgb = select(1.055 * pow(c, vec3f(1.0 / 2.4)) - 0.055, c * 12.92, c <= vec3f(0.0031308));
    return vec4f(rgb, uniforms.color.a * coverage(in.point));
}
