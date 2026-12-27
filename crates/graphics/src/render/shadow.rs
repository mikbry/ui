//! Analytic signed-distance pipeline for `Primitive::Shadow` (#481 round
//! 8). See `shadow.wgsl` for the fragment-shader math this wires up.
//!
//! Unlike `render::image`/`render::backdrop`, this lane is wired into both
//! [`super::Renderer`] (native) and [`super::embedded::EmbeddedRenderer`]
//! (host-owned, the `mikui-web` `webgpu-canvas` path `examples/
//! shadcn-parity/webgpu.html` actually drives): a shadow is drawn the same
//! way everywhere, not native-only, so the browser path doesn't silently
//! keep an older shape.
//!
//! No bind group, no texture, no sampler — every input the shader needs
//! (the shadow's own rect size, per-corner radii, `spread`/`blur_radius`-
//! derived falloff, and already-linearized color) rides on the vertex, the
//! same shape `render::image`'s rounded-rect SDF clip uses for its own
//! `rect_size`/`corner_radius`.

use super::buffer_init::BufferInit as _;
use bytemuck::{Pod, Zeroable};

use crate::tessellation::clamp_corner_radii;
use crate::types::{ActiveTransform, Point, Primitive, Rect, Shadow};

/// The painter's linear falloff width per unit of `Shadow::blur_radius`.
pub(crate) const BLUR_EXTENT_PER_RADIUS: f32 = 0.7;

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
pub(crate) struct ShadowVertex {
    position: [f32; 3],
    local_pos: [f32; 2],
    rect_size: [f32; 2],
    corner_radii: [f32; 4],
    hard_amount: f32,
    blur_extent: f32,
    color: [f32; 4],
}

impl ShadowVertex {
    const ATTRIBUTES: [wgpu::VertexAttribute; 7] = wgpu::vertex_attr_array![
        0 => Float32x3,
        1 => Float32x2,
        2 => Float32x2,
        3 => Float32x4,
        4 => Float32,
        5 => Float32,
        6 => Float32x4,
    ];

    fn layout() -> wgpu::VertexBufferLayout<'static> {
        wgpu::VertexBufferLayout {
            array_stride: std::mem::size_of::<Self>() as wgpu::BufferAddress,
            step_mode: wgpu::VertexStepMode::Vertex,
            attributes: &Self::ATTRIBUTES,
        }
    }
}

/// Map `shadow` into NDC plus the per-vertex SDF inputs `shadow.wgsl`'s
/// fragment stage needs — the analytic-shadow analogue of
/// `render::image::image_vertices`. The drawn quad spans `shadow.rect`
/// expanded by `hard_amount + blur_extent` (CSS `spread + blur_radius *
/// 0.7`, #516's retune of the `expand_amount` every earlier round of #481
/// and `tessellation::tessellate_shadow` used — `hard_amount` carries a
/// negative CSS `spread` through unclamped, #516, so this sum can itself
/// go negative for a small-blur, negative-spread layer; `Rect::expand`
/// floors the resulting quad size at `0.0` rather than go negative) plus
/// a `device_pixel_ratio`-
/// scaled margin, so the falloff's own analytic-AA fringe at its outer edge
/// is never clipped by the quad's own boundary at any device pixel ratio
/// (#481 round 10) — see the margin's own doc comment below. `local_pos` is
/// relative to
/// `shadow.rect`'s own top-left — *not* the drawn quad's — so it goes
/// negative on the quad's outer corners; `shadow.wgsl`'s SDF math only
/// cares about position relative to `rect_size`'s own center, which is
/// unaffected by that offset.
///
/// #507: `shadow.offset_x`/`offset_y` shift the box the SDF is evaluated
/// against — the shape `shadow.rect`/`corner_radii` describes, cast
/// `offset_x, offset_y` away from where it's cast from — by translating
/// the reference origin both the quad and `local_pos` are built from
/// (`origin` below) before anything else runs. `shadow.wgsl`'s own SDF math
/// never sees an absolute position, only `local_pos` relative to that
/// origin and `rect_size`'s own center, so shifting the origin shifts the
/// rendered box with no shader change, no new vertex attribute, and no
/// change to `corner_radii`'s own clamping (still computed against the
/// un-shifted `shadow.rect`, which is the shape's own size/footprint, not
/// its paint position). `0.0, 0.0` (every pre-#507 call site) makes
/// `origin == shadow.rect.origin` exactly, reproducing the old
/// symmetric-expansion-only behavior bit-for-bit.
/// `transform` (#267) is applied the same way `render::gui_vertices`/
/// `render::image::image_vertices` apply theirs: only to the final
/// NDC-feeding `px` corners, strictly after `local_pos`/`rect_size` are
/// derived from the untransformed `quad`/`shadow.rect`, so the SDF the
/// fragment shader evaluates stays in the shadow's own unrotated local
/// space; opacity multiplies only `color`'s alpha channel, matching this
/// lane's own straight (non-premultiplied) `ALPHA_BLENDING`.
pub(crate) fn shadow_vertices(
    shadow: &Shadow,
    width: f32,
    height: f32,
    device_pixel_ratio: f32,
    transform: Option<&ActiveTransform>,
) -> [ShadowVertex; 6] {
    let width = width.max(1.0);
    let height = height.max(1.0);

    let origin = Point::new(
        shadow.rect.origin.x + shadow.offset_x,
        shadow.rect.origin.y + shadow.offset_y,
    );

    // #516: no `.max(0.0)` here — CSS `box-shadow`'s second `shadow-sm`
    // layer (`0 1px 2px -1px rgb(0 0 0 / 0.1)`) has a *negative* spread,
    // which must shrink the box the SDF is evaluated against, not clamp to
    // a plain `spread: 0.0` shadow. `shadow.wgsl`'s own SDF math already
    // handles this correctly with no shader change at all: `s = sdf -
    // hard_amount` grows `s` (shrinks the box) for a negative
    // `hard_amount` exactly the same way `sd_round_box`'s own corner-radii
    // identity does for `spread`'s positive case, just in the other
    // direction — there is nothing CSS-spread-specific being clamped away
    // here, only a stale non-negative assumption nothing in this pipeline
    // actually required. `Rect::expand` below already floors the resulting
    // quad's *size* at `0.0` on its own, so an extreme negative spread
    // degenerates to a zero-size (invisible) quad rather than a negative
    // one, with no extra guard needed here.
    let hard_amount = shadow.spread;
    // #516: retuned from `0.35` to `0.7` — #524 shipped the real two-layer
    // `shadow-sm` magnitude but left this falloff-width fudge untouched,
    // and a real-Chrome pixel measurement on the `webgpu-canvas` fixture
    // (`examples/shadcn-parity/webgpu.html`, not the native offscreen
    // Lavapipe harness this crate's own GPU tests run on — the two differ
    // in blend space, sRGB vs. this renderer's documented linear
    // contract) showed why: at the card's bottom edge, `0.35` made the
    // shadow fully decay to background by y+3 below the border, while
    // shadcn's own reference was still measurably non-zero through y+4.
    // `0.7` (not CSS's own blur-to-sigma rule of thumb, `blur_radius /
    // 2`) is the value that actually reproduces shadcn's falloff *depth*
    // on that real screenshot; the three per-corner-safe probe columns
    // sampled (card center and both edges) agreed to within a byte.
    let blur_extent = shadow.blur_radius.max(0.0) * BLUR_EXTENT_PER_RADIUS;
    // Past the falloff's own outer edge (`s == w + aa * 0.5` in
    // `shadow.wgsl`) so its analytic-AA fringe is never cut off by the
    // drawn quad's own boundary. `aa` there is `shadow.wgsl`'s own
    // `fwidth(s)`, which is ~1 logical pixel *per device pixel ratio* — at
    // a ratio above 1.0 it shrinks below one logical pixel, but at a ratio
    // *below* 1.0 (`crates/web/src/canvas.rs`'s own `resize` clamps only to
    // `device_pixel_ratio.max(0.0001)`, not up to 1.0 — a real, reachable
    // case per #481 round 10 review, e.g. a zoomed-out browser tab) it
    // grows past one logical pixel, and a margin fixed at 1.0 stops being
    // enough: the ramp's own zero point falls outside the quad before the
    // falloff finishes, clipping a soft edge into an incorrect hard cutoff.
    // `1.0 / device_pixel_ratio` tracks `aa`'s own growth 1:1 (double the
    // ~`aa / 2` the ramp actually needs past `hard_amount + blur_extent`,
    // for headroom), `.max(1.0)` keeps every ratio >= 1.0 at exactly the
    // original fixed margin this crate has always shipped and tested
    // against.
    //
    // #267 review follow-up: `node_scale` folds the active transform's own
    // uniform scale factor into the same divisor, for the identical reason
    // `device_pixel_ratio` is already there — `px`/`py` below apply
    // `transform.affine` to this quad's corners *after* `margin` is baked
    // into its size, so a scaled-down node shrinks the margin right along
    // with the rest of the quad. Without this, a transformed shadow's
    // falloff fringe can fall outside the drawn quad entirely at a small
    // enough scale, the same hard-cutoff bug the device-pixel-ratio case
    // above already fixed once. `1.0` for every untransformed caller
    // (`transform: None`), leaving this margin exactly as before #267.
    let node_scale = transform.map_or(1.0, |t| t.affine.a.hypot(t.affine.b));
    let margin = (1.0 / (device_pixel_ratio * node_scale).max(0.0001)).max(1.0);
    let quad = Rect::new(origin, shadow.rect.size).expand(hard_amount + blur_extent + margin);

    let corners = [
        (quad.origin.x, quad.origin.y),
        (quad.origin.x + quad.size.width, quad.origin.y),
        (quad.origin.x, quad.origin.y + quad.size.height),
        (
            quad.origin.x + quad.size.width,
            quad.origin.y + quad.size.height,
        ),
    ];
    let px = corners.map(|(x, y)| match transform {
        Some(transform) => {
            let p = transform.affine.apply(Point::new(x, y));
            (p.x, p.y)
        }
        None => (x, y),
    });
    let rect_size = [shadow.rect.size.width, shadow.rect.size.height];
    // Clamped the same way every other rounded-rect caller in this crate
    // clamps against its own *un-expanded* rect (`components::card`'s
    // `rounded_rect_path`, `tessellation::clamp_corner_radii`'s own
    // callers) — `shadow.wgsl`'s SDF is only valid up to that bound.
    // Clamped against `shadow.rect` itself (the shape's own footprint),
    // not `origin` — an offset shifts where the shape paints, never its
    // own size, so the radius clamp must stay keyed to the un-shifted
    // rect exactly as before #507.
    let clamped = clamp_corner_radii(shadow.rect, shadow.corner_radii);
    let corner_radii = [
        clamped.top_left,
        clamped.top_right,
        clamped.bottom_right,
        clamped.bottom_left,
    ];
    let [r, g, b, _] = shadow.color.to_linear_rgba();
    // `* 0.6`: `tessellate_shadow`'s own blur-opacity fudge, preserved
    // verbatim (`components::shadow::emit_shadow`'s own doc) — not
    // retuned by this round's rewrite.
    let mut effective_alpha = shadow.color.a * 0.6;
    if let Some(transform) = transform {
        effective_alpha *= transform.opacity;
    }
    let color = [r, g, b, effective_alpha];

    let vertex = |i: usize| ShadowVertex {
        position: [
            (px[i].0 / width) * 2.0 - 1.0,
            1.0 - (px[i].1 / height) * 2.0,
            0.0,
        ],
        // Relative to the *untransformed* `corners`/`origin` — not the
        // possibly-rotated `px` — so the SDF the fragment shader evaluates
        // stays in the shadow's own unrotated local space (same contract
        // `render::gui_vertices`/`render::image::image_vertices` keep for
        // their own `local_pos`).
        local_pos: [corners[i].0 - origin.x, corners[i].1 - origin.y],
        rect_size,
        corner_radii,
        hard_amount,
        blur_extent,
        color,
    };

    [
        vertex(0),
        vertex(1),
        vertex(2),
        vertex(1),
        vertex(3),
        vertex(2),
    ]
}

/// Batch every `Primitive::Shadow` in `primitives` into one vertex buffer's
/// worth of data (6 vertices each) — the Shadow-lane analogue of the
/// triangle lane's own per-command batching (`render::gui_vertices`), so a
/// contiguous `RenderCommand::Shadow` run costs one buffer and one draw
/// call regardless of how many shadows it covers, not one of each per
/// shadow (unlike `Image`, this lane needs no per-primitive bind group, so
/// batching is free).
pub(crate) fn shadow_vertices_for_range(
    primitives: &[Primitive],
    width: f32,
    height: f32,
    device_pixel_ratio: f32,
    transform: Option<&ActiveTransform>,
) -> Vec<ShadowVertex> {
    let mut vertices = Vec::with_capacity(primitives.len() * 6);
    for primitive in primitives {
        if let Primitive::Shadow(shadow) | Primitive::BackdropWithShadow { shadow, .. } = primitive
        {
            vertices.extend(shadow_vertices(
                shadow,
                width,
                height,
                device_pixel_ratio,
                transform,
            ));
        }
    }
    vertices
}

/// Build the `Shadow` pipeline against `format`/`sample_count`/
/// `fragment_entry_point` — mirrors `render::image::build_image_pipeline`'s
/// shape, minus the bind group layout (this lane samples no texture).
/// `fragment_entry_point` picks between `shadow.wgsl`'s `fs_shadow`
/// (already-linear pass-through — [`super::Renderer`]'s own choice, same
/// as its `ui_pipeline`'s hardcoded `"fs_ui_triangles"`) and
/// `fs_shadow_encode_srgb` (the manual OETF
/// [`super::embedded::EmbeddedColorSpace::EncodedUnorm`] needs) — see
/// `ui_triangles.wgsl`'s own two entry points for the precedent.
///
/// Every real dispatch path now builds [`build_shadow_pipeline_clip_masked`]
/// instead (#511) — this plain variant is kept only for the standalone
/// GPU acceptance tests that build a pipeline directly, all gated behind
/// `gpu-tests`, hence the `cfg_attr` below (same pattern
/// `render::image::build_image_pipeline` uses).
#[cfg_attr(not(feature = "gpu-tests"), allow(dead_code))]
pub(crate) fn build_shadow_pipeline(
    device: &wgpu::Device,
    format: wgpu::TextureFormat,
    sample_count: u32,
    fragment_entry_point: &str,
) -> wgpu::RenderPipeline {
    let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
        label: Some("mikui-graphics Shadow Shader"),
        source: wgpu::ShaderSource::Wgsl(include_str!("shadow.wgsl").into()),
    });
    let layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
        label: Some("mikui-graphics Shadow Pipeline Layout"),
        bind_group_layouts: &[],
        immediate_size: 0,
    });
    let targets = [Some(wgpu::ColorTargetState {
        format,
        blend: Some(wgpu::BlendState::ALPHA_BLENDING),
        write_mask: wgpu::ColorWrites::ALL,
    })];
    device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
        label: Some("mikui-graphics Shadow Pipeline"),
        layout: Some(&layout),
        vertex: wgpu::VertexState {
            module: &shader,
            entry_point: Some("vs_shadow"),
            compilation_options: wgpu::PipelineCompilationOptions::default(),
            buffers: &[Some(ShadowVertex::layout())],
        },
        primitive: wgpu::PrimitiveState::default(),
        depth_stencil: None,
        multisample: wgpu::MultisampleState {
            count: sample_count,
            mask: !0,
            alpha_to_coverage_enabled: false,
        },
        fragment: Some(wgpu::FragmentState {
            module: &shader,
            entry_point: Some(fragment_entry_point),
            compilation_options: wgpu::PipelineCompilationOptions::default(),
            targets: &targets,
        }),
        multiview_mask: None,
        cache: None,
    })
}

/// The #511 clip-masked counterpart to [`build_shadow_pipeline`] — same
/// shader module and vertex stage, but through
/// `clip_masked_fragment_entry_point` (`"fs_shadow_clip_masked"` or
/// `"fs_shadow_encode_srgb_clip_masked"`) and a pipeline layout that adds
/// `clip_mask_layout`'s bind group at `@group(0)` (this lane has no other
/// bind group to displace, unlike `build_ui_pipeline_clip_masked`'s
/// `@group(1)`). A separate function, not `build_shadow_pipeline` with an
/// extra parameter — see that function's own sibling
/// `build_ui_pipeline_clip_masked`'s doc for why: every existing caller of
/// `build_shadow_pipeline` keeps building the exact zero-bind-group
/// pipeline it always has.
pub(crate) fn build_shadow_pipeline_clip_masked(
    device: &wgpu::Device,
    format: wgpu::TextureFormat,
    sample_count: u32,
    clip_masked_fragment_entry_point: &str,
    clip_mask_layout: &wgpu::BindGroupLayout,
) -> wgpu::RenderPipeline {
    let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
        label: Some("mikui-graphics Shadow Clip-Masked Shader"),
        source: wgpu::ShaderSource::Wgsl(include_str!("shadow.wgsl").into()),
    });
    let layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
        label: Some("mikui-graphics Shadow Clip-Masked Pipeline Layout"),
        bind_group_layouts: &[Some(clip_mask_layout)],
        immediate_size: 0,
    });
    let targets = [Some(wgpu::ColorTargetState {
        format,
        blend: Some(wgpu::BlendState::ALPHA_BLENDING),
        write_mask: wgpu::ColorWrites::ALL,
    })];
    device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
        label: Some("mikui-graphics Shadow Clip-Masked Pipeline"),
        layout: Some(&layout),
        vertex: wgpu::VertexState {
            module: &shader,
            entry_point: Some("vs_shadow"),
            compilation_options: wgpu::PipelineCompilationOptions::default(),
            buffers: &[Some(ShadowVertex::layout())],
        },
        primitive: wgpu::PrimitiveState::default(),
        depth_stencil: None,
        multisample: wgpu::MultisampleState {
            count: sample_count,
            mask: !0,
            alpha_to_coverage_enabled: false,
        },
        fragment: Some(wgpu::FragmentState {
            module: &shader,
            entry_point: Some(clip_masked_fragment_entry_point),
            compilation_options: wgpu::PipelineCompilationOptions::default(),
            targets: &targets,
        }),
        multiview_mask: None,
        cache: None,
    })
}

/// Build a GPU vertex buffer from already-computed `vertices` — same
/// per-frame-buffer-per-lane shape `render::image::image_vertex_buffer`
/// and the triangle lane's own `make_triangles` closure use. `None` for an
/// empty slice (a `RenderCommand::Shadow` range that — degenerately —
/// contained no actual `Primitive::Shadow`, which never happens through
/// `classify_primitive` but costs nothing to guard against here too).
pub(crate) fn shadow_vertex_buffer(
    device: &wgpu::Device,
    vertices: &[ShadowVertex],
) -> Option<wgpu::Buffer> {
    if vertices.is_empty() {
        return None;
    }
    Some(
        device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("mikui-graphics Shadow Vertices"),
            contents: bytemuck::cast_slice(vertices),
            usage: wgpu::BufferUsages::VERTEX,
        }),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::types::{Color, CornerRadii, Point, Rect, Size};

    #[test]
    fn shadow_wgsl_parses_and_validates() {
        // #511: static naga validation for the clip-mask coverage math
        // added to `shadow.wgsl` — the same safety net
        // `super::super::ui_triangles_wgsl_parses_and_validates`/
        // `present_wgsl_parses_and_validates` already give their own
        // shaders, catching a typo in the default `test` job rather than
        // only on a GPU-gated path.
        use wgpu::naga;
        let module = naga::front::wgsl::parse_str(include_str!("shadow.wgsl"))
            .expect("shadow WGSL must parse");
        let mut validator = naga::valid::Validator::new(
            naga::valid::ValidationFlags::all(),
            naga::valid::Capabilities::all(),
        );
        validator
            .validate(&module)
            .expect("shadow WGSL must pass naga validation");
    }

    fn shadow(rect: Rect, spread: f32, blur_radius: f32, radii: CornerRadii) -> Shadow {
        Shadow {
            rect,
            blur_radius,
            spread,
            color: Color::rgba(0.0, 0.0, 0.0, 0.5),
            corner_radii: radii,
            offset_x: 0.0,
            offset_y: 0.0,
        }
    }

    #[test]
    fn shadow_vertices_cover_rect_expanded_by_hard_amount_plus_blur_extent_plus_margin() {
        let rect = Rect::new(Point::new(50.0, 50.0), Size::new(100.0, 100.0));
        let s = shadow(rect, 2.0, 10.0, CornerRadii::all(0.0));
        let verts = shadow_vertices(&s, 400.0, 400.0, 1.0, None);
        // expand = spread (2.0) + blur_radius * 0.7 (7.0) + margin (1.0) = 10.0
        let expand = 10.0_f32;
        let expected_origin = rect.origin.x - expand;
        // local_pos at vertex 0 (quad's own top-left) is relative to
        // `rect.origin`, so it must read exactly `-expand` on both axes.
        assert!((verts[0].local_pos[0] - (expected_origin - rect.origin.x)).abs() < 1e-4);
        assert!((verts[0].local_pos[0] + expand).abs() < 1e-4);
        assert!((verts[0].local_pos[1] + expand).abs() < 1e-4);
    }

    /// #267 review follow-up (bug 2, the shadow-side half): `margin` only
    /// ever accounted for `device_pixel_ratio`, not the active transform's
    /// own scale — which is applied to this quad's corners *after* `margin`
    /// is baked into its (pre-transform) size, so a scaled-down node
    /// shrinks the margin right along with the quad, the same clipped-AA-
    /// fringe bug the triangle lane's `QUAD_AA_FEATHER_PX` padding had.
    /// `local_pos` is built from the *untransformed* quad corners (see this
    /// function's own doc), so it directly reflects `margin`'s pre-
    /// transform size, same as the test above.
    #[test]
    fn shadow_vertices_grows_the_margin_as_the_active_transforms_scale_shrinks() {
        let rect = Rect::new(Point::new(50.0, 50.0), Size::new(100.0, 100.0));
        let s = shadow(rect, 2.0, 10.0, CornerRadii::all(0.0));
        let transform = ActiveTransform {
            affine: crate::types::Affine2::around_pivot(Point::new(100.0, 100.0), 0.0, 0.25),
            opacity: 1.0,
        };
        let verts = shadow_vertices(&s, 400.0, 400.0, 1.0, Some(&transform));
        // margin grows from 1.0 (node_scale 1.0, device_pixel_ratio 1.0) to
        // 1.0 / 0.25 = 4.0 at scale 0.25, so expand = spread (2.0) +
        // blur_radius * 0.7 (7.0) + margin (4.0) = 13.0 — vs. 10.0 at
        // scale 1.0 (the test above).
        let expand = 13.0_f32;
        assert!((verts[0].local_pos[0] + expand).abs() < 1e-4);
        assert!((verts[0].local_pos[1] + expand).abs() < 1e-4);
    }

    #[test]
    fn shadow_vertices_carry_rect_size_and_clamped_radii_on_every_vertex() {
        let rect = Rect::new(Point::new(10.0, 10.0), Size::new(20.0, 8.0));
        // top_left: 100.0 is past half the shorter side (4.0) — must clamp.
        let radii = CornerRadii {
            top_left: 100.0,
            top_right: 1.0,
            bottom_right: 2.0,
            bottom_left: 3.0,
        };
        let s = shadow(rect, 0.0, 0.0, radii);
        let verts = shadow_vertices(&s, 200.0, 200.0, 1.0, None);
        for v in &verts {
            assert_eq!(v.rect_size, [20.0, 8.0]);
            assert_eq!(v.corner_radii, [4.0, 1.0, 2.0, 3.0]);
        }
    }

    #[test]
    fn shadow_vertices_carry_hard_amount_and_blur_extent() {
        let rect = Rect::new(Point::new(0.0, 0.0), Size::new(40.0, 40.0));
        let s = shadow(rect, 3.0, 20.0, CornerRadii::all(0.0));
        let verts = shadow_vertices(&s, 200.0, 200.0, 1.0, None);
        for v in &verts {
            assert_eq!(v.hard_amount, 3.0);
            assert!((v.blur_extent - 14.0).abs() < 1e-5); // 20.0 * 0.7
        }
    }

    /// #516: CSS `shadow-sm`'s second layer (`0 1px 2px -1px rgb(0 0 0 /
    /// 0.1)`) has a negative `spread` — `hard_amount` must carry that
    /// through unclamped (shrinking the SDF box, not clamping to a plain
    /// `spread: 0.0`), unlike the pre-#516 `shadow.spread.max(0.0)`.
    #[test]
    fn shadow_vertices_carry_negative_hard_amount_unclamped() {
        let rect = Rect::new(Point::new(0.0, 0.0), Size::new(40.0, 40.0));
        let s = shadow(rect, -1.0, 2.0, CornerRadii::all(0.0));
        let verts = shadow_vertices(&s, 200.0, 200.0, 1.0, None);
        for v in &verts {
            assert_eq!(
                v.hard_amount, -1.0,
                "a negative CSS spread must reach the shader unclamped"
            );
        }
    }

    /// #516: an extreme negative spread (beyond the blur/margin that would
    /// otherwise offset it) must degenerate to a zero-size quad via
    /// `Rect::expand`'s own floor, never a negative one.
    #[test]
    fn shadow_vertices_with_extreme_negative_spread_never_produce_a_negative_size_quad() {
        let rect = Rect::new(Point::new(50.0, 50.0), Size::new(10.0, 10.0));
        let s = shadow(rect, -1000.0, 0.0, CornerRadii::all(0.0));
        let verts = shadow_vertices(&s, 400.0, 400.0, 1.0, None);
        for v in &verts {
            assert!(
                v.position[0].is_finite() && v.position[1].is_finite(),
                "an extreme negative spread must not produce a NaN/degenerate NDC position"
            );
        }
    }

    #[test]
    fn shadow_vertices_carry_linearized_color_with_060_effective_alpha() {
        let rect = Rect::new(Point::new(0.0, 0.0), Size::new(40.0, 40.0));
        let mut s = shadow(rect, 0.0, 0.0, CornerRadii::all(0.0));
        s.color = Color::rgba(0.0, 0.0, 0.0, 0.3);
        let verts = shadow_vertices(&s, 200.0, 200.0, 1.0, None);
        let expected = s.color.to_linear_rgba();
        for v in &verts {
            assert_eq!(v.color[0], expected[0]);
            assert_eq!(v.color[1], expected[1]);
            assert_eq!(v.color[2], expected[2]);
            assert!((v.color[3] - 0.3 * 0.6).abs() < 1e-5);
        }
    }

    /// #507: a directional offset shifts the box the SDF is evaluated
    /// against — translating the reference origin both the quad and
    /// `local_pos` are built from — without touching `rect_size`/
    /// `corner_radii` (the shape's own un-shifted footprint) at all.
    /// Comparing an offset shadow against the same shadow at
    /// `offset_x/y: 0.0` isolates exactly that: every vertex's `local_pos`
    /// is *unchanged* (each vertex index is still "this corner of the
    /// quad, relative to its own — now-shifted — origin", so the shader
    /// sees the identical SDF input either way), `rect_size`/
    /// `corner_radii` stay unchanged, and only the NDC `position` moves —
    /// by exactly `offset` in framebuffer space — carrying the whole
    /// (shape + sample frame) to its new screen position.
    #[test]
    fn shadow_vertices_offset_shifts_ndc_only_leaving_local_pos_rect_size_and_radii_unchanged() {
        let rect = Rect::new(Point::new(50.0, 50.0), Size::new(100.0, 60.0));
        let radii = CornerRadii {
            top_left: 4.0,
            top_right: 3.0,
            bottom_right: 2.0,
            bottom_left: 1.0,
        };
        let plain = shadow(rect, 2.0, 10.0, radii);
        let mut offset = plain;
        offset.offset_x = 5.0;
        offset.offset_y = -3.0;

        let width = 400.0;
        let height = 400.0;
        let plain_verts = shadow_vertices(&plain, width, height, 1.0, None);
        let offset_verts = shadow_vertices(&offset, width, height, 1.0, None);

        for (p, o) in plain_verts.iter().zip(offset_verts.iter()) {
            assert_eq!(o.rect_size, p.rect_size, "offset must not resize the shape");
            assert_eq!(
                o.corner_radii, p.corner_radii,
                "offset must not reshape the corner radii"
            );
            assert_eq!(o.hard_amount, p.hard_amount);
            assert_eq!(o.blur_extent, p.blur_extent);
            assert_eq!(
                o.local_pos, p.local_pos,
                "local_pos is relative to the (already-shifted) origin, so \
                 it must read identically with or without an offset — the \
                 shape's own SDF input never changes, only where it ends \
                 up on screen"
            );

            // NDC `position` moves the opposite way on y (screen y grows
            // down, `position.y` grows *up*, per the `1.0 - ...` flip
            // below) — in framebuffer pixels, the drawn quad must have
            // moved by exactly `+offset`.
            let expected_dx_ndc = offset.offset_x / width * 2.0;
            let expected_dy_ndc = -offset.offset_y / height * 2.0;
            assert!((o.position[0] - p.position[0] - expected_dx_ndc).abs() < 1e-4);
            assert!((o.position[1] - p.position[1] - expected_dy_ndc).abs() < 1e-4);
        }
    }

    #[test]
    fn shadow_vertices_for_range_batches_only_shadow_primitives() {
        let rect = Rect::new(Point::new(0.0, 0.0), Size::new(10.0, 10.0));
        let s = shadow(rect, 0.0, 0.0, CornerRadii::all(0.0));
        let primitives = vec![
            Primitive::Shadow(s),
            Primitive::Quad(crate::types::Quad {
                rect,
                fill: Color::rgba(1.0, 1.0, 1.0, 1.0),
                corner_radii: CornerRadii::all(0.0),
                stroke: None,
            }),
            Primitive::Shadow(s),
        ];
        let verts = shadow_vertices_for_range(&primitives, 100.0, 100.0, 1.0, None);
        assert_eq!(verts.len(), 12, "two Shadow primitives, 6 vertices each");
    }

    // ---- GPU acceptance tests (#481 round 8) -------------------------------
    //
    // Replaces `shadow_vector_gpu.rs`'s own triangulated-vs-vector corner
    // comparison entirely: that test existed to prove the vector lane's
    // rounded corner excluded a point the triangulated lane's
    // `corner_radii`-blind square still painted (#219/#212's bug class,
    // #279's fix). Now every `Primitive::Shadow` draws through this one
    // analytic pipeline regardless of the `slug` feature, so there is no
    // second, unfixed lane left to compare against — #488 (the triangulated
    // lane's own version of that bug) closes for free. This keeps the same
    // regression pin (the exact corner point must read untouched) against
    // this pipeline directly.
    #[cfg(feature = "gpu-tests")]
    mod gpu {
        use super::super::*;
        use crate::render::offscreen::OffscreenRenderer;
        use crate::types::{Color, CornerRadii, Point, Rect, Size};

        const W: u32 = 64;
        const H: u32 = 64;

        fn harness() -> OffscreenRenderer {
            OffscreenRenderer::new(W, H).expect(
                "offscreen adapter/device must be available on the CI Vulkan/Lavapipe runner",
            )
        }

        fn render(shadow: Shadow, clear: wgpu::Color) -> Vec<u8> {
            let renderer = harness();
            let pipeline =
                build_shadow_pipeline(renderer.device(), renderer.format(), 1, "fs_shadow");
            let vertices = shadow_vertices(&shadow, W as f32, H as f32, 1.0, None);
            let buffer = shadow_vertex_buffer(renderer.device(), &vertices)
                .expect("a shadow always produces 6 vertices");
            let mut encoder =
                renderer
                    .device()
                    .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                        label: Some("shadow-pipeline test encoder"),
                    });
            {
                let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                    label: Some("shadow-pipeline test pass"),
                    color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                        view: renderer.view(),
                        depth_slice: None,
                        resolve_target: None,
                        ops: wgpu::Operations {
                            load: wgpu::LoadOp::Clear(clear),
                            store: wgpu::StoreOp::Store,
                        },
                    })],
                    depth_stencil_attachment: None,
                    timestamp_writes: None,
                    occlusion_query_set: None,
                    multiview_mask: None,
                });
                pass.set_pipeline(&pipeline);
                pass.set_vertex_buffer(0, buffer.slice(..));
                pass.draw(0..vertices.len() as u32, 0..1);
            }
            renderer.queue().submit(Some(encoder.finish()));
            renderer
                .read_rgba()
                .expect("offscreen readback must succeed")
        }

        fn texel(pixels: &[u8], x: u32, y: u32) -> [u8; 4] {
            let idx = ((y * W + x) * 4) as usize;
            [
                pixels[idx],
                pixels[idx + 1],
                pixels[idx + 2],
                pixels[idx + 3],
            ]
        }

        fn is_drawn(px: [u8; 4]) -> bool {
            px[0] > 2 || px[1] > 2 || px[2] > 2
        }

        /// `test_rect` (`16..48`) expanded by `spread: 4.0` to `12..52`, with
        /// its radius-8 corner grown to `8 + 4 = 12` (the SDF-offset identity
        /// `shadow.wgsl`'s own doc comment proves). The exact corner pixel of
        /// the *expanded* square, `(12, 12)`, sits `sqrt(12² + 12²) ≈
        /// 16.97px` from that corner's arc center (`24, 24`) — well past the
        /// grown radius of `12` — so the rounded corner must exclude it,
        /// while a straight-edge point in the halo must still be painted.
        #[test]
        fn rounded_corner_excludes_the_unrounded_squares_own_corner_pixel() {
            let rect = Rect::new(Point::new(16.0, 16.0), Size::new(32.0, 32.0));
            let shadow = Shadow {
                rect,
                blur_radius: 0.0,
                spread: 4.0,
                color: Color::rgba(1.0, 0.0, 0.0, 1.0),
                corner_radii: CornerRadii::all(8.0),
                offset_x: 0.0,
                offset_y: 0.0,
            };
            let pixels = render(shadow, wgpu::Color::BLACK);

            let edge_probe = texel(&pixels, 32, 13);
            assert!(
                is_drawn(edge_probe),
                "a straight-edge point in the halo must be painted — got {edge_probe:?}"
            );

            let corner_probe = texel(&pixels, 12, 12);
            assert!(
                !is_drawn(corner_probe),
                "the rounded corner must leave the unrounded square's own \
                 corner pixel the untouched clear color (#219/#212's bug \
                 class, #488's triangulated-lane counterpart) — got {corner_probe:?}"
            );
        }

        /// The plateau requirement every #481 round has pinned one way or
        /// another: well inside `hard_amount` (CSS `spread`), the composited
        /// alpha must be exactly `color.a * 0.6`, the same blend a
        /// `blur_radius: 0.0` shadow already paints — this analytic shader
        /// has no separate "core" draw at all, so this is really a proof
        /// the SDF offset lands the plateau boundary at the right place,
        /// not evidence of a second code path agreeing with a first.
        #[test]
        fn core_plateau_matches_blur_radius_zero_exactly() {
            let rect = Rect::new(Point::new(16.0, 16.0), Size::new(32.0, 32.0));
            let color = Color::rgba(0.0, 0.0, 0.0, 0.5);
            let blurred = Shadow {
                rect,
                blur_radius: 40.0,
                spread: 2.0,
                color,
                corner_radii: CornerRadii::all(0.0),
                offset_x: 0.0,
                offset_y: 0.0,
            };
            let flat = Shadow {
                blur_radius: 0.0,
                ..blurred
            };
            let probe = (32, 17); // deep inside `rect`, away from every edge.

            let blurred_pixels = render(blurred, wgpu::Color::WHITE);
            let flat_pixels = render(flat, wgpu::Color::WHITE);
            let blurred_byte = texel(&blurred_pixels, probe.0, probe.1);
            let flat_byte = texel(&flat_pixels, probe.0, probe.1);
            assert_eq!(
                blurred_byte, flat_byte,
                "deep inside the spread core, a large blur_radius must read \
                 identically to blur_radius: 0.0 — got blurred {blurred_byte:?}, \
                 flat {flat_byte:?}"
            );
        }
    }
}
