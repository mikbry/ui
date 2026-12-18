//! Cross-consumer integration test for `card` (#141, Sprint 8 plan v2 §4.3).
//!
//! Renders the triangulated and vector lanes of `components::card` through
//! #106's offscreen Lavapipe harness and reads back pixels, proving the two
//! lanes agree everywhere they should and differ exactly where #141 says
//! they should:
//!
//! - the vector lane's corners are genuinely rounded with per-fragment AA;
//!   since #212, `tessellate_quad` also rounds `Quad::corner_radii` instead
//!   of ignoring it — the pre-#141/#212 "rounded" card was in fact a
//!   square-corner approximation, but the triangulated lane is no longer
//!   that — and since #496 that rounded corner is itself analytically
//!   anti-aliased (`ui_triangles.wgsl`'s SDF coverage test), not the #212
//!   faceted polygon's hard edge;
//! - the vector lane's border stays inset within the card's own rect, same
//!   as the triangulated lane's border rects — a regression Codex round-1
//!   review of #141 caught (a stroke centered on the fill's outer boundary
//!   painted half the border outside the rect) and that the original
//!   version of this test, using one color for fill+stroke on a
//!   full-viewport card, could not have caught.
//!
//! `card()` itself is a compile-time branch on the `slug` feature, so with
//! `slug` on (required here for the `SlugAdapter`) the public entry point
//! only ever reaches the vector lane. The triangulated reference below is
//! therefore the same `Quad` push `components::card`'s private
//! `card_triangulated` does, inlined here rather than exposed across module
//! boundaries just for this test — not a second implementation, the same one
//! copied so both lanes can render in a single binary.
//!
//! Dual-gated like [`super::linear_blend_gpu`] (`gpu-tests`) and
//! [`super::slug_gpu`] (`slug`).

use bytemuck::cast_slice;
use wgpu::util::DeviceExt;

use super::offscreen::OffscreenRenderer;
use super::{
    build_ui_pipeline, gui_vertices, scene_vector_paths, vector_path_paints, INTERMEDIATE_FORMAT,
};
use crate::theme::CardStyle;
use crate::{components, Color, CornerRadii, Point, Quad, Rect, Scene, Size, Stroke};
use mikui_vector2d_wgpu::SlugAdapter;

const W: u32 = 64;
const H: u32 = 64;

const RED: [u8; 4] = [255, 0, 0, 255];
const GREEN: [u8; 4] = [0, 255, 0, 255];
const BLUE: [u8; 4] = [0, 0, 255, 255];

const RED_COLOR: Color = Color::rgba(1.0, 0.0, 0.0, 1.0);
const GREEN_COLOR: Color = Color::rgba(0.0, 1.0, 0.0, 1.0);

fn harness() -> OffscreenRenderer {
    let renderer = OffscreenRenderer::new(W, H)
        .expect("offscreen adapter/device must be available on the CI Vulkan/Lavapipe runner");
    let info = renderer.adapter_info();
    eprintln!(
        "card-vector offscreen adapter: name={:?} backend={:?} device_type={:?}",
        info.name, info.backend, info.device_type
    );
    assert_eq!(
        info.backend,
        wgpu::Backend::Vulkan,
        "card-vector GPU test must select the Vulkan backend (#106 contract)"
    );
    assert_eq!(
        info.device_type,
        wgpu::DeviceType::Cpu,
        "card-vector GPU test must run on a CPU (Lavapipe) adapter (#106 contract)"
    );
    // The harness target is the same linear format the windowed UI pipeline
    // composites into, so a byte readback here means what it would downstream.
    assert_eq!(renderer.format(), INTERMEDIATE_FORMAT);
    renderer
}

/// Fill (red), stroke (green), and background (blue) are three *distinct*
/// pure primary colors — `0.0`/`1.0` channels are fixed points of the
/// sRGB↔linear conversion (`srgb_to_linear(0.0) == 0.0`,
/// `srgb_to_linear(1.0) == 1.0`), so every readback byte is exactly `0` or
/// `255` regardless of which lane linearizes it, and no float-tolerance
/// window is needed on the assertions below.
///
/// Codex round-1 review of #141: the original version of this test used the
/// *same* color for fill and stroke, and a card sized to the whole
/// viewport — both choices hid the border-bleeds-outside-the-rect
/// regression the review caught (identical colors make the border
/// invisible against the fill; a full-viewport card leaves no background
/// margin to show the border painting past the rect). Distinct colors plus
/// [`test_rect`]'s margin make both the corner-rounding and the border-inset
/// behavior directly observable in the readback.
fn test_style() -> CardStyle {
    CardStyle {
        fill: RED_COLOR,
        stroke: GREEN_COLOR,
        stroke_width: 4.0,
        corner_radius: 8.0,
        shadow: None,
    }
}

/// A 32×32 card centered in the 64×64 target, leaving a 16px background
/// margin on every side — room enough to see the border if it bleeds past
/// the card's own bounds, and room enough for the radius-8 corners to clip a
/// multi-pixel region.
fn test_rect() -> Rect {
    Rect::new(Point::new(16.0, 16.0), Size::new(32.0, 32.0))
}

fn render_to_offscreen(
    draw: impl FnOnce(&OffscreenRenderer, &mut wgpu::CommandEncoder),
) -> Vec<u8> {
    let renderer = harness();
    let mut encoder = renderer
        .device()
        .create_command_encoder(&wgpu::CommandEncoderDescriptor {
            label: Some("card-vector-gpu test encoder"),
        });
    draw(&renderer, &mut encoder);
    renderer.queue().submit(Some(encoder.finish()));
    renderer
        .read_rgba()
        .expect("offscreen readback must succeed")
}

/// Render through the real UI triangle pipeline — the pre-#141 behavior and
/// the feature-off behavior today. Mirrors `components::card::card_triangulated`'s
/// `Quad` push by hand (see module docs for why this can't call that function
/// directly from here).
fn render_triangulated(rect: Rect, style: &CardStyle) -> Vec<u8> {
    let mut scene = Scene::new(Size::new(W as f32, H as f32));
    scene.quad(Quad {
        rect,
        fill: style.fill,
        corner_radii: CornerRadii::all(style.corner_radius),
        stroke: Some(Stroke {
            color: style.stroke,
            width: style.stroke_width,
        }),
    });
    let triangles = crate::tessellation::tessellate_scene(&scene);
    let vertices = gui_vertices(&triangles, W as f32, H as f32, None);

    render_to_offscreen(|renderer, encoder| {
        let pipeline =
            build_ui_pipeline(renderer.device(), INTERMEDIATE_FORMAT, 1, "fs_ui_triangles");
        let buffer = renderer
            .device()
            .create_buffer_init(&wgpu::util::BufferInitDescriptor {
                label: Some("card-triangulated test vertices"),
                contents: cast_slice(&vertices),
                usage: wgpu::BufferUsages::VERTEX,
            });
        let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("card-triangulated test pass"),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: renderer.view(),
                depth_slice: None,
                resolve_target: None,
                ops: wgpu::Operations {
                    load: wgpu::LoadOp::Clear(wgpu::Color::BLUE),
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
    })
}

/// Render through the real `components::card` public entry point + the real
/// `SlugAdapter` — with `slug` enabled this is exactly what a consumer's
/// frame draws today.
fn render_vector(rect: Rect, style: &CardStyle) -> Vec<u8> {
    let mut scene = Scene::new(Size::new(W as f32, H as f32));
    components::card(&mut scene, rect, *style);
    let paths = scene_vector_paths(&scene.primitives);
    assert_eq!(
        paths.len(),
        2,
        "card must emit a fill path and a separate border annulus path"
    );
    let (paints, _) = vector_path_paints(&paths, None);

    render_to_offscreen(|renderer, encoder| {
        let adapter = SlugAdapter::new(renderer.device(), renderer.format(), 1);
        let prepared = adapter
            .prepare_path_paints(
                renderer.device(),
                renderer.queue(),
                [W as f32, H as f32],
                1.0,
                &paints,
            )
            .expect("card's fill + stroke must produce at least one paint");
        let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("card-vector test pass"),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: renderer.view(),
                depth_slice: None,
                resolve_target: None,
                ops: wgpu::Operations {
                    load: wgpu::LoadOp::Clear(wgpu::Color::BLUE),
                    store: wgpu::StoreOp::Store,
                },
            })],
            depth_stencil_attachment: None,
            timestamp_writes: None,
            occlusion_query_set: None,
            multiview_mask: None,
        });
        adapter.draw(&mut pass, &prepared);
    })
}

/// Same as [`render_vector`], but threading `transform` into
/// [`vector_path_paints`] exactly as `render/mod.rs`'s own `VectorPath`
/// render-command arm does (#267 P1 review follow-up) — the two GPU tests
/// below are the end-to-end proof that a `Card`'s vector fill/border
/// actually rotates/scales with its node, not just that the CPU seam
/// functions compute the right numbers (see `vector_path_paints_rotation_
/// and_scale_match_directly_transforming_the_placed_screen_point` in
/// `render/mod.rs` for that narrower, math-only check).
fn render_vector_with_transform(
    rect: Rect,
    style: &CardStyle,
    transform: Option<&crate::types::ActiveTransform>,
) -> Vec<u8> {
    let mut scene = Scene::new(Size::new(W as f32, H as f32));
    components::card(&mut scene, rect, *style);
    let paths = scene_vector_paths(&scene.primitives);
    let (paints, rotation) = vector_path_paints(&paths, transform);

    render_to_offscreen(|renderer, encoder| {
        let adapter = SlugAdapter::new(renderer.device(), renderer.format(), 1);
        let prepared = adapter.prepare_rotated_path_paints(
            renderer.device(),
            renderer.queue(),
            [W as f32, H as f32],
            1.0,
            &paints,
            rotation,
        );
        let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("card-vector-transform test pass"),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: renderer.view(),
                depth_slice: None,
                resolve_target: None,
                ops: wgpu::Operations {
                    load: wgpu::LoadOp::Clear(wgpu::Color::BLUE),
                    store: wgpu::StoreOp::Store,
                },
            })],
            depth_stencil_attachment: None,
            timestamp_writes: None,
            occlusion_query_set: None,
            multiview_mask: None,
        });
        if let Some(prepared) = prepared {
            adapter.draw(&mut pass, &prepared);
        }
    })
}

/// #267 P1 review repro, verbatim: "`set_scale(card, 0.0)` leaves the card's
/// vector fill/border fully visible". With the fix, a scale-0 active
/// transform must make the card disappear entirely — every pixel in the
/// target, including its exact center (where the unscaled card's solid
/// fill would otherwise sit), must read back as the clear color.
#[test]
fn card_set_scale_zero_renders_as_pure_background() {
    let node = crate::types::ActiveTransform {
        affine: crate::types::Affine2::around_pivot(test_rect().center(), 0.0, 0.0),
        opacity: 1.0,
    };
    let pixels = render_vector_with_transform(test_rect(), &test_style(), Some(&node));
    for y in 0..H {
        for x in 0..W {
            assert_eq!(
                texel(&pixels, x, y),
                BLUE,
                "pixel ({x}, {y}) must be pure background once the card's \
                 active transform collapses its scale to 0.0"
            );
        }
    }
}

/// #267 P1 review repro: a card's chrome must rotate with its node, not
/// stay fixed while an active rotation is in effect. [`test_rect`] is
/// square, which a rotated-vs-unrotated test can't distinguish from a
/// no-op — this test uses its own elongated rect instead, so a 90-degree
/// rotation visibly swaps which axis is "long".
#[test]
fn card_rotated_90_degrees_moves_its_footprint() {
    // A rect well off-center and non-square, so a 90-degree rotation about
    // its own center visibly swaps which edge is "long" — a bug that left
    // rotation unapplied (origin/scale fixed up, orientation untouched) or
    // mis-signed (rotated the wrong way) is distinguishable from the
    // correct result at the probe points below.
    let rect = Rect::new(Point::new(8.0, 24.0), Size::new(48.0, 16.0));
    let style = CardStyle {
        corner_radius: 0.0,
        ..test_style()
    };
    let unrotated = render_vector_with_transform(rect, &style, None);
    let node = crate::types::ActiveTransform {
        affine: crate::types::Affine2::around_pivot(
            rect.center(),
            std::f32::consts::FRAC_PI_2,
            1.0,
        ),
        opacity: 1.0,
    };
    let rotated = render_vector_with_transform(rect, &style, Some(&node));

    // `style`'s 4px-wide border insets the fill 4px from the rect's own
    // edge on every side (see `test_style`'s module doc), so the
    // unrotated fill region is x (12, 52), y (28, 36). (20, 32) and
    // (32, 20) both sit a comfortable 3.5px+ past the nearest fill/
    // background boundary either side of the rotation — unlike (12, 32)/
    // (32, 12) (0.5px from an edge, squarely inside the ~1px AA feather
    // `card_vector_vs_triangulated`'s own module doc warns about), so the
    // rotated and unrotated checks below can't be confused with an
    // AA-blended pixel reading as neither pure color.
    assert_eq!(
        texel(&unrotated, 20, 32),
        RED,
        "sanity: unrotated fill point"
    );
    assert_eq!(
        texel(&unrotated, 32, 20),
        BLUE,
        "sanity: unrotated background point"
    );

    // A 90-degree rotation about the rect's own center (32, 32) maps that
    // center-relative geometry onto its own transpose: the long axis that
    // used to run along x now runs along y. (20, 32) — along the old long
    // (x) axis — rotates to background; (32, 20) — along the new long (y)
    // axis post-rotation — rotates to fill. `rect` is symmetric about its
    // own center on both axes, so +90 and -90 degrees land on the exact
    // same footprint here — this test can only catch "rotation ignored",
    // not a mis-signed direction; direction is pinned separately by the
    // CPU-only `pack`/`vs_slug` round-trip tests in
    // `mikui-vector2d-wgpu`'s own test module, which use an off-center
    // fixture sensitive to the sign.
    assert_eq!(
        texel(&rotated, 20, 32),
        BLUE,
        "post-rotation, the old long-axis point must no longer be covered"
    );
    assert_eq!(
        texel(&rotated, 32, 20),
        RED,
        "post-rotation, the new long-axis point must now be covered"
    );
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

/// `cargo test -p mikui-graphics --features 'gpu-tests slug' card_vector_vs_triangulated`
/// — the exact name Sprint 8 plan v2 §4.3 and issue #141's acceptance
/// criteria name.
///
/// [`test_rect`] spans x/y `16..48`; [`test_style`]'s border is 4px wide, so
/// the border band is `16..20` (top/left) and `44..48` (bottom/right) on
/// each axis, and the radius-8 corners clip a multi-pixel region at each
/// corner. Every point below is checked on *both* lanes: the triangulated
/// lane (rounded since #212, analytically anti-aliased since #496 — see
/// `tessellate_quad`) is the independent reference the vector lane must
/// match everywhere, including now at the corners. Every probe point here
/// sits comfortably outside either lane's ~1px AA feather, so both still
/// read as the exact flat color asserted below.
#[test]
fn card_vector_vs_triangulated() {
    let triangulated = render_triangulated(test_rect(), &test_style());
    let vector = render_vector(test_rect(), &test_style());

    // The exact corner pixel: its center (16.5, 16.5) is ~10.61px from the
    // radius-8 arc's own center (24, 24) — 2.6px outside the radius, far
    // past the faceted polygon's sub-pixel deviation from a true arc — so
    // since #212 both lanes clip it to the background, the same precise
    // corner-roundedness #141 established for the vector lane alone.
    assert_eq!(
        texel(&triangulated, 16, 16),
        BLUE,
        "triangulated corner is rounded too (#212): the exact corner pixel must show the \
         background through it"
    );
    assert_eq!(
        texel(&vector, 16, 16),
        BLUE,
        "vector corner is rounded: the exact corner pixel must show the background through it"
    );

    // Well inside the corner's radius (but off the exact corner pixel, and
    // inside the border's inner edge too): fill on both lanes.
    assert_eq!(texel(&triangulated, 23, 23), RED);
    assert_eq!(texel(&vector, 23, 23), RED);

    // Border-inset regression (Codex round-1 review of #141): a pixel just
    // *outside* the card's rect, on each of the four sides, must be
    // background on both lanes — the border must never paint past the
    // rect it was given. A stroke centered on the fill's own outer boundary
    // (the bug) would paint `stroke_width / 2` = 2px past this point.
    for (x, y, side) in [
        (32, 13, "top"),
        (32, 51, "bottom"),
        (13, 32, "left"),
        (51, 32, "right"),
    ] {
        assert_eq!(
            texel(&triangulated, x, y),
            BLUE,
            "triangulated {side}: 3px outside the rect must be background"
        );
        assert_eq!(
            texel(&vector, x, y),
            BLUE,
            "vector {side}: 3px outside the rect must be background — the border must not bleed past the card's bounds"
        );
    }

    // Inside the 4px border band, away from any corner: border color on both
    // lanes, proving the border is actually drawn (not shrunk away from the
    // edge either).
    for (x, y, side) in [
        (32, 18, "top"),
        (32, 46, "bottom"),
        (18, 32, "left"),
        (46, 32, "right"),
    ] {
        assert_eq!(
            texel(&triangulated, x, y),
            GREEN,
            "triangulated {side} border band must be border-colored"
        );
        assert_eq!(
            texel(&vector, x, y),
            GREEN,
            "vector {side} border band must be border-colored"
        );
    }

    // The center, well past the border band, is fill on both lanes.
    assert_eq!(texel(&triangulated, 32, 32), RED);
    assert_eq!(texel(&vector, 32, 32), RED);
}

/// Codex round-2 review of #141: a 32×8 card with an 8px border (stroke
/// width equals the card's shorter dimension) must not vanish — it must
/// cover the whole interior. The round-1 fix (a stroke centered on an inset
/// centerline rect) collapsed that centerline rect to nothing here, leaving
/// only the red fill visible; the outer-minus-inner annulus construction
/// (the round-2 fix) instead degenerates the inner *hole* to nothing, so the
/// border still covers the entire outer shape.
#[test]
fn card_border_covers_the_whole_interior_when_stroke_width_consumes_a_dimension() {
    let rect = Rect::new(Point::new(16.0, 28.0), Size::new(32.0, 8.0));
    let style = CardStyle {
        fill: RED_COLOR,
        stroke: GREEN_COLOR,
        stroke_width: 8.0,
        corner_radius: 0.0,
        shadow: None,
    };

    let vector = render_vector(rect, &style);
    assert_eq!(
        texel(&vector, 32, 32),
        GREEN,
        "the card's entire interior must be border-colored once stroke_width consumes the \
         shorter dimension — the border must not vanish and leave only the fill visible"
    );
    assert_eq!(
        texel(&vector, 17, 29),
        GREEN,
        "a near-edge interior pixel must also be border-colored"
    );
    // Still must not bleed past the card's own rect (the round-1 fix).
    assert_eq!(
        texel(&vector, 32, 24),
        BLUE,
        "above the rect must stay background"
    );
    assert_eq!(
        texel(&vector, 32, 40),
        BLUE,
        "below the rect must stay background"
    );
}

/// Codex round-2 review of #141: with radius 4 and stroke width 8
/// (`stroke_width >= 2 * radius`), a centerline-inset border's own radius
/// (the round-1 fix) clamped to zero, producing a square-cornered outer
/// silhouette wider than the fill's rounded one — painting the border at the
/// card's exact corner pixel, outside the fill's own rounded silhouette. The
/// outer-minus-inner annulus construction (the round-2 fix) always uses the
/// fill's own unmodified contour as the border's outer edge, so the exact
/// corner pixel stays background regardless of `stroke_width`.
#[test]
fn card_border_preserves_the_outer_radius_when_stroke_width_is_large() {
    let rect = Rect::new(Point::new(12.0, 12.0), Size::new(40.0, 40.0));
    let style = CardStyle {
        fill: RED_COLOR,
        stroke: GREEN_COLOR,
        stroke_width: 8.0,
        corner_radius: 4.0,
        shadow: None,
    };

    let vector = render_vector(rect, &style);
    assert_eq!(
        texel(&vector, 12, 12),
        BLUE,
        "the card's exact corner pixel must stay background: the border's outer radius must \
         match the fill's rounded corner, not a squared-off wider silhouette"
    );
    // Just inside the rounded corner's radius, in the border band: covered.
    assert_eq!(texel(&vector, 15, 15), GREEN);
}

/// #502 review round 2's own fix had a round-3 regression (advisor-caught,
/// not shipped): `quad_color` compared the outer SDF directly against
/// `stroke_width` with no floor, so when `stroke_width` consumes the whole
/// shorter dimension (the "collapsed hole" case #141 Codex round 2 already
/// fixed once for the then-separate stroke ring), the exact center line of
/// an *even*-sized rect sits precisely on the level set where that compare
/// crosses zero — blending fill and stroke 50/50 across the whole center
/// row instead of reading as solid stroke color. This rect's height is
/// *odd* (9, not 32/40 like the other tests here) specifically so a real
/// pixel center lands exactly on that level set; an even height would let
/// this test pass even unfixed (the level set falls between two pixel
/// centers, missing it entirely).
#[test]
fn card_border_does_not_blend_fill_into_stroke_at_a_collapsed_hole() {
    let rect = Rect::new(Point::new(16.0, 28.0), Size::new(32.0, 9.0));
    let style = CardStyle {
        fill: RED_COLOR,
        stroke: GREEN_COLOR,
        stroke_width: 100.0, // clamped to half the shorter side (4.5), collapsing the hole
        corner_radius: 2.0,
        shadow: None,
    };

    let triangulated = render_triangulated(rect, &style);

    assert_eq!(
        texel(&triangulated, 32, 32),
        GREEN,
        "a stroke_width wide enough to collapse the inner hole must leave the \
         whole interior solid stroke color, not a 50/50 fill/stroke blend"
    );
}
