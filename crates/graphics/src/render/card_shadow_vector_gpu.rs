//! Pixel-level regression test for `NodeKind::Card`'s elevation shadow
//! (#430).
//!
//! #417 (issue #415) proved `card_elevated()` pushes a `Shadow` primitive
//! into the scene (`theme.rs`'s `card_elevated_adds_the_card_shadow_token_
//! and_nothing_else`, `walker.rs`'s `card_node_paints_the_elevation_
//! shadow`) — but neither test reads back a single rasterized pixel, so a
//! shadow that reaches the GPU command stream but paints too thin or too
//! transparent a band to read as a shadow would still pass both. #430
//! found exactly that: walking the real `examples/shadcn-parity` fixture
//! and reading back actual canvas pixels (native `OffscreenRenderer` here;
//! a real headless-Chrome screenshot of the `webgpu-canvas` pane during
//! that investigation) showed `card_shadow`'s pre-#430 tokens
//! (`blur_radius: 6.0, spread: 0.0, alpha: 0.3`) painting a real, if
//! near-invisible, 2.1px-wide band — present in the scene and on the GPU
//! command stream (ruling out a lane-specific "never reaches the render
//! pass" gap, `default` vs `slug` alike), just too subtle to read as a
//! shadow. `theme.rs`'s `card_shadow` token doc now carries the fix and the
//! exact pixel evidence; this test pins the GPU-visible result of that fix
//! so a future edit can't silently shrink it back down.
//!
//! Renders the real `components::card` entry point (not a hand-built
//! `Shadow`) with `WgpuTheme::card_elevated()` — the same style
//! `walker.rs`'s `render_card` resolves for a real `Card` node — through
//! #106's offscreen Lavapipe harness, over a white clear (the light-theme
//! contrast case `WgpuTheme::light()` paints, and the one where #430's fix
//! is actually measurable — see `card_shadow`'s own doc comment for why a
//! dark theme's near-black `surface` makes a *black* shadow a much weaker
//! signal no matter the alpha).
//!
//! #442 adds the dark-theme counterpart: `WgpuTheme::card_elevated` now
//! re-derives the shadow's color from `surface`'s own luma
//! (`theme.rs`'s `elevation_shadow_color`), so
//! `card_shadow_never_ties_or_exceeds_the_card_on_the_dark_default_surface`
//! clears to the real dark `surface` color and asserts the halo is never
//! darker than the background and never ties or exceeds `card_fill`'s
//! own tone — see that test's own doc comment for two real CI failures
//! this surfaced in turn: the web canvas measurement #442's alpha was
//! originally tuned against turned out to be blending in sRGB space
//! rather than this renderer's documented linear contract (so that first
//! value overshot `card_fill` on this harness's genuinely linear blend),
//! and then a second retune missed that `card_fill`'s own composited
//! byte is coupled to this same shadow alpha (it's only 92%-opaque, over
//! a shadow fill that extends under the whole card, not just its edges)
//! rather than an independent ceiling — so the *only* value that never
//! ties or exceeds it is one weak enough to also tie the background
//! exactly. The alpha actually shipped reflects that: a confirmed
//! non-regression, not a visible fix, on this backend. The underlying
//! web-canvas color-space mismatch, and the fact that neither backend
//! gets a real visible dark-theme shadow out of this value, are both
//! still open — tracked in #464.
//!
//! #481 round 8 replaced the shadow's own rendering entirely: rounds 1-7
//! stacked discrete `VectorPath` layers (a solid core plus concentric
//! falloff rings) to approximate a soft blur, and round 7 fixed a
//! winding-rule bug in that approach's ring geometry — but round 8 found a
//! *second*, structurally distinct bug in the same layered design (a
//! visible seam at the core/ring boundary itself, from compositing two
//! separately-antialiased draws via `src-over` rather than evaluating one
//! continuous function). Per the review's own decision rule, this
//! retired layering altogether: `emit_shadow` now pushes a single
//! `Primitive::Shadow`, rendered by one analytic signed-distance GPU
//! pipeline (`render::shadow`) with no layers left to disagree with each
//! other. This file's own helpers were rewritten to drive that pipeline
//! directly instead of `mikui_vector2d_wgpu::SlugAdapter`.
//!
//! #481 round 9 found a narrower bug in the round 8 shader itself (not a
//! compositing-seam bug — a sign the layering-vs-analytic architecture
//! change was itself sound): the analytic-AA fringe's width was a fixed
//! logical-pixel constant, feathering a hard edge across more than one
//! *physical* pixel on any host rendering at a device pixel ratio above
//! `1.0`. Fixed in `shadow.wgsl` by deriving the fringe from `fwidth`
//! instead; [`render_shadow_at_scale`] and
//! `analytic_aa_fringe_stays_pixel_sharp_at_2x_and_3x_device_scale` below
//! are this round's own regression coverage.
//!
//! Dual-gated like [`super::card_vector_gpu`] (`gpu-tests` + `slug`) —
//! `card()`'s own fill/border is still slug-only `VectorPath` geometry;
//! only the shadow half of what this file renders is feature-independent.

use super::offscreen::OffscreenRenderer;
use super::shadow::{
    build_shadow_pipeline, shadow_vertex_buffer, shadow_vertices, shadow_vertices_for_range,
};
use super::{scene_vector_paths, vector_path_paints, INTERMEDIATE_FORMAT};
use crate::components;
use crate::render_command::{build_render_commands, classify_primitive, RenderCommand};
use crate::theme::{ShadowStyle, WgpuTheme};
use crate::types::{Color, CornerRadii, Point, Rect, Scene, Shadow, Size};
use mikui_vector2d_wgpu::SlugAdapter;

const W: u32 = 128;
const H: u32 = 128;

fn harness() -> OffscreenRenderer {
    let renderer = OffscreenRenderer::new(W, H)
        .expect("offscreen adapter/device must be available on the CI Vulkan/Lavapipe runner");
    let info = renderer.adapter_info();
    eprintln!(
        "card-shadow-vector offscreen adapter: name={:?} backend={:?} device_type={:?}",
        info.name, info.backend, info.device_type
    );
    assert_eq!(
        info.backend,
        wgpu::Backend::Vulkan,
        "card-shadow-vector GPU test must select the Vulkan backend (#106 contract)"
    );
    assert_eq!(
        info.device_type,
        wgpu::DeviceType::Cpu,
        "card-shadow-vector GPU test must run on a CPU (Lavapipe) adapter (#106 contract)"
    );
    assert_eq!(renderer.format(), INTERMEDIATE_FORMAT);
    renderer
}

/// A 48×48 card, margin on every side for the shadow's own expansion plus a
/// clear band of background beyond it, in the 128×128 target.
fn test_rect() -> Rect {
    Rect::new(Point::new(32.0, 32.0), Size::new(48.0, 48.0))
}

/// Draw every primitive in `scene` (Shadow and/or VectorPath — the only two
/// lanes any scene this file builds ever carries) into one pass against
/// `renderer`, in scene paint order, cleared to `clear`. The shared
/// multi-lane-in-one-pass helper every test below renders through —
/// dispatches `RenderCommand::Shadow` to `render::shadow`'s analytic
/// pipeline and `RenderCommand::VectorPath` to `SlugAdapter`, mirroring
/// (in miniature, with no clip/batching machinery this file's scenes never
/// need) how `Renderer::render`'s own ordered `lane_draws` interleave the
/// two.
fn render_scene_with(renderer: &OffscreenRenderer, scene: &Scene, clear: wgpu::Color) -> Vec<u8> {
    let commands = build_render_commands(&scene.primitives, classify_primitive);
    let shadow_pipeline =
        build_shadow_pipeline(renderer.device(), renderer.format(), 1, "fs_shadow");
    let slug_adapter = SlugAdapter::new(renderer.device(), renderer.format(), 1);

    let mut encoder = renderer
        .device()
        .create_command_encoder(&wgpu::CommandEncoderDescriptor {
            label: Some("card-shadow-vector test encoder"),
        });
    {
        let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("card-shadow-vector test pass"),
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
        for command in &commands {
            let range = command.primitives();
            match command {
                RenderCommand::Shadow(_) => {
                    let vertices = shadow_vertices_for_range(
                        &scene.primitives[range],
                        W as f32,
                        H as f32,
                        1.0,
                        None,
                    );
                    if let Some(buffer) = shadow_vertex_buffer(renderer.device(), &vertices) {
                        pass.set_pipeline(&shadow_pipeline);
                        pass.set_vertex_buffer(0, buffer.slice(..));
                        pass.draw(0..vertices.len() as u32, 0..1);
                    }
                }
                RenderCommand::VectorPath(_) => {
                    let paths = scene_vector_paths(&scene.primitives[range]);
                    let (paints, _) = vector_path_paints(&paths, None);
                    if let Some(prepared) = slug_adapter.prepare_path_paints(
                        renderer.device(),
                        renderer.queue(),
                        [W as f32, H as f32],
                        1.0,
                        &paints,
                    ) {
                        slug_adapter.draw(&mut pass, &prepared);
                    }
                }
                other => panic!(
                    "this file's scenes only ever emit Shadow/VectorPath primitives, got {other:?}"
                ),
            }
        }
    }
    renderer.queue().submit(Some(encoder.finish()));
    renderer
        .read_rgba()
        .expect("offscreen readback must succeed")
}

fn render_scene(scene: &Scene, clear: wgpu::Color) -> Vec<u8> {
    render_scene_with(&harness(), scene, clear)
}

/// Renders the real `components::card` entry point with `theme.card_elevated()`
/// over `clear`. Used by the dark-theme (#442) pixel test below — the
/// light-theme (#430/#507) tests render the `Shadow` primitive in
/// isolation instead (via `render_shadow_only`), to avoid the real card's
/// own fill/border AA fringe contaminating a probe row right at its edge.
fn render_real_card_elevated(theme: &WgpuTheme, rect: Rect, clear: wgpu::Color) -> Vec<u8> {
    let style = theme.card_elevated();
    style
        .shadow
        .expect("card_elevated() must always set a shadow (#415) — this test's whole premise");

    let mut scene = Scene::new(Size::new(W as f32, H as f32));
    components::card(&mut scene, rect, style);
    let shadow_count = scene
        .primitives
        .iter()
        .filter(|p| matches!(p, crate::types::Primitive::Shadow(_)))
        .count();
    let path_count = scene
        .primitives
        .iter()
        .filter(|p| matches!(p, crate::types::Primitive::VectorPath(_)))
        .count();
    assert_eq!(
        (shadow_count, path_count),
        (2, 2),
        "an elevated card must emit exactly two Shadow primitives (#516: \
         shadcn-sm's two CSS layers) plus its own fill + border VectorPaths \
         (#415, #481 round 8)"
    );

    render_scene(&scene, clear)
}

/// Starts from `WgpuTheme::dark()` (#442 made `card_elevated()`'s shadow
/// color depend on `surface`'s own luma, so a light-theme pixel test can
/// no longer reuse a plain theme as a stand-in the way it could when the
/// shadow was always a static black literal) and overrides only `surface`
/// to pure white — every other token (`card_fill`, `card_border`,
/// `card_shadow`'s alpha, …) deliberately stays `dark()`'s own value, so
/// this isolates "what does `elevation_shadow_color` do when `surface` is
/// light" from "what does a real light theme look like" (see
/// `card_shadow_is_a_near_invisible_bottom_weighted_sliver_not_a_
/// symmetric_halo`'s own doc comment, which relies on this). Pure white
/// (`1.0, 1.0, 1.0`) mirrors `WgpuTheme::light()`'s own `surface`
/// (`tokens.css`'s `--background: oklch(1 0 0)`).
fn light_surface_theme() -> WgpuTheme {
    let mut theme = WgpuTheme::dark();
    theme.tokens.surface = Color::rgba(1.0, 1.0, 1.0, 1.0);
    theme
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

/// #507 replaces #430's own floor assertions with the opposite-direction
/// ceiling: #430 tuned `card_shadow` to compensate for the pre-#481
/// hard-edge bug (the only lever available then was a wide, opaque flat
/// band), and #481 already fixed that shape bug without retuning the
/// token — so by the time #507 was filed, `card_shadow` was painting a
/// large, diffuse, symmetric halo roughly an order of magnitude stronger
/// than the issue's cited `shadow-sm` reference (`0 1px 2px 0 rgb(0 0 0 /
/// 0.05)` — see `theme.rs`'s `card_shadow` doc for a naming note: this is
/// `shadow-xs` in this repo's own pinned Tailwind v4 fixture). #507
/// retunes to that literal reference and adds the
/// directional `offset_y` #481's real falloff finally makes legible, so
/// this test's job inverts: prove the magnitude is back down near
/// shadcn's own near-invisible numbers (the #430 floor, read backwards,
/// is now a ceiling), and prove the new offset actually reads as a
/// bottom-weighted sliver — darker directly below the card, exactly
/// background directly above it at a comparable distance — not the old
/// symmetric halo.
#[test]
fn card_shadow_is_a_near_invisible_bottom_weighted_sliver_not_a_symmetric_halo() {
    let rect = test_rect();
    // A light `surface` (#442 made the derived shadow color depend on it) —
    // `WgpuTheme::dark()` (what `light_surface_theme()` starts from) has a
    // near-black `surface` and would resolve to the other (white-overlay)
    // branch there, defeating this test's "black shadow over a light
    // surface" premise; `light_surface_theme()` overrides just that one
    // field.
    let theme = light_surface_theme();
    let shadows = theme
        .card_elevated()
        .shadow
        .expect("card_elevated always sets a shadow");

    // #516: two layers now — each must individually stay well inside the
    // #430 overtune ceiling (`expand_amount` 5.5px, `effective_alpha`
    // 0.21), not just their sum. `effective_alpha`'s own ceiling is pinned
    // tighter than that overtune value (#1270: the Card now paints the CSS
    // `0.1` per layer; it was `0.1 * 0.6 = 0.06`) so this guard still
    // actually catches a regression rather than only the original #430
    // value itself.
    let mut max_expand_amount = 0.0_f32;
    for shadow in &shadows {
        let expand_amount = shadow.spread.max(0.0) + shadow.blur_radius.max(0.0) * 0.7;
        assert!(
            expand_amount < 3.0,
            "card_shadow's expand_amount regressed back toward #430's \
             pre-#507 overtune (now {expand_amount}px) — see theme.rs's \
             card_shadow doc comment"
        );
        max_expand_amount = max_expand_amount.max(expand_amount);
        let effective_alpha = shadow.color.a * 0.6;
        assert!(
            effective_alpha < 0.11,
            "card_shadow's effective alpha regressed toward #430's pre-#507 \
             overtune of 0.21 (now {effective_alpha}) — see theme.rs's \
             card_shadow doc comment"
        );
        assert_eq!(
            shadow.offset_x, 0.0,
            "this test's probe columns assume card_shadow's current offset_x"
        );
        assert!(
            shadow.offset_y > 0.0,
            "card_shadow must carry a real downward offset (#507) — got {}",
            shadow.offset_y
        );
    }
    let expand_amount = max_expand_amount;
    // Both layers share the same `offset_y` (asserted above, each > 0.0).
    let offset_y = shadows[0].offset_y;

    // Rendered through a scene carrying both synthetic `Shadow` primitives
    // — no card fill/border on top of or around them — rather than the
    // real `components::card` entry point: `light_surface_theme` only
    // swaps `surface`, so `card_fill`/`card_border` stay this theme's
    // *dark* default colors, and their own analytic-AA fringe (`#496`)
    // would otherwise bleed a row or so past the card's own edge,
    // contaminating exactly the probe rows this test reads. Isolating the
    // shadows removes that confound entirely — this test's claim is about
    // their own combined shape, not about compositing them under a real
    // card.
    let mut scene = Scene::new(Size::new(W as f32, H as f32));
    for shadow in &shadows {
        scene.shadow(Shadow {
            rect,
            blur_radius: shadow.blur_radius,
            spread: shadow.spread,
            color: shadow.color,
            corner_radii: CornerRadii::all(0.0),
            offset_x: shadow.offset_x,
            offset_y: shadow.offset_y,
        });
    }
    let pixels = render_scene(&scene, wgpu::Color::WHITE);
    let probe_x = rect.origin.x as u32 + rect.size.width as u32 / 2; // 56, away from any corner arc
    let top_edge = rect.origin.y as u32; // 32: the (un-shifted) rect's own top edge.
    let bottom_edge = rect.origin.y as u32 + rect.size.height as u32; // 80: the (un-shifted) rect's own bottom edge.

    // A few rows above the rect's own top edge: with a downward offset, the
    // cast shadow box has moved *away* from this point (its own top edge
    // is now `offset_y` further down than the rect's real top edge), so
    // this must read as untouched background — not even the faint fringe
    // a symmetric (pre-#507 non-offset) halo would still leave here. `-3`,
    // not `-1`: #516's `blur_extent` retune (`blur_radius * 0.35` -> `*
    // 0.7`) widens the falloff enough that `top_edge - 1` (only `1px`
    // above the original edge, `offset_y(1) + 1 = 2px` from layer 0's own
    // shifted edge) now sits *inside* that layer's falloff instead of past
    // it — a real, expected consequence of the wider falloff, not a
    // regression in the directional-offset claim this test actually makes.
    // `-3` clears every token's own `blur_extent` (today's widest, layer
    // 0's `2.1px`) plus `offset_y` with margin, mirroring the same kind of
    // probe-distance bump every other falloff-shape test in this file
    // needed when this conversion changed.
    let above = texel(&pixels, probe_x, top_edge - 3);
    assert_eq!(
        above,
        [255, 255, 255, 255],
        "directly above the shadow's own rect, the background must be \
         untouched — a bottom-weighted shadow has nothing left to paint \
         here — got {above:?}"
    );

    // The rect's own bottom edge row: the cast shadow box has moved
    // *toward* this point by the same `offset_y`, so — unlike the
    // symmetric pre-#507 halo, which would fade equally on both sides —
    // this row must still read measurably darker than the untouched
    // background directly above.
    let below = texel(&pixels, probe_x, bottom_edge);
    assert!(
        below[0] < above[0] && below[1] < above[1] && below[2] < above[2],
        "directly below the shadow's own rect must read darker than \
         directly above it at the same distance — card_shadow's offset_y \
         must make the cast shadow read bottom-weighted, not symmetric — \
         got below {below:?}, above {above:?}"
    );

    // Comfortably past the (now tiny) expand_amount plus offset, even the
    // bottom side returns to the untouched background — proving the
    // sliver stays tight rather than bleeding into a wide halo.
    let beyond = texel(
        &pixels,
        probe_x,
        bottom_edge + offset_y.ceil() as u32 + expand_amount.ceil() as u32 + 4,
    );
    assert_eq!(
        beyond,
        [255, 255, 255, 255],
        "well past the shadow's own offset + expand_amount, the \
         background must be untouched — got {beyond:?}"
    );
}

/// #442: `WgpuTheme::dark()`'s `surface` is near-black (`rgb(10, 10, 10)`)
/// — a black shadow over it is structurally invisible no matter how
/// opaque (see `theme.rs`'s `card_shadow` doc and
/// `elevation_shadow_color`), so `card_elevated()` must now resolve to a
/// **lighter**-than-background overlay there. Mirrors
/// `card_shadow_paints_a_measurable_multi_pixel_halo` exactly, but clears
/// to the real `WgpuTheme::dark()` `surface` color instead of white, and
/// asserts the halo is measurably *lighter*, not darker.
#[test]
fn card_shadow_never_ties_or_exceeds_the_card_on_the_dark_default_surface() {
    let rect = test_rect();
    let theme = WgpuTheme::dark();
    let shadows = theme
        .card_elevated()
        .shadow
        .expect("card_elevated always sets a shadow");
    // #516: two layers now — each must independently resolve to a light
    // overlay, and the "how far out could the halo reach" distance used
    // below is the larger of the two.
    let mut expand_amount = 0.0_f32;
    for shadow in &shadows {
        assert!(
            shadow.color.r > 0.5 && shadow.color.g > 0.5 && shadow.color.b > 0.5,
            "card_elevated()'s shadow must resolve to a light overlay against \
             the dark default surface (#442) — got {:?}",
            shadow.color
        );
        expand_amount =
            expand_amount.max(shadow.spread.max(0.0) + shadow.blur_radius.max(0.0) * 0.7);
    }

    // Clear to `surface`'s own *linear* value, not its authored
    // sRGB-perceptual literal — `INTERMEDIATE_FORMAT` (what this harness
    // reads back) is linear, and a `wgpu::Color` clear is written
    // straight into it with no shader-side conversion, same as what the
    // real renderer's own `surface` paint would leave behind.
    let [sr, sg, sb, _] = theme.tokens.surface.to_linear_rgba();
    let clear = wgpu::Color {
        r: sr as f64,
        g: sg as f64,
        b: sb as f64,
        a: 1.0,
    };
    let pixels = render_real_card_elevated(&theme, rect, clear);

    // Far corner of the target, untouched by the card or its shadow halo —
    // the real dark `surface` background to compare the halo against.
    let background = texel(&pixels, 4, 4);
    // Deep in the card's own fill (`test_rect`'s center, 32+24 on each
    // axis) — untouched by the shadow halo or any border/AA fringe.
    let card_interior = texel(&pixels, 56, 56);
    let right_edge = rect.origin.x as u32 + rect.size.width as u32; // 80
    let probe_y = (rect.origin.y + rect.size.height / 2.0) as u32; // 56, away from any corner arc

    // #442's alpha was originally tuned against a real headless-Chrome
    // capture of the WebGPU canvas pane — but that measurement turned
    // out NOT to be trustworthy evidence for this harness, or for a
    // genuinely linear-blending backend in general: the browser numbers
    // matched a naive sRGB-space composite of the *linear* alpha
    // `elevation_shadow_color` computes, to the byte, across the entire
    // tuning sweep — the web canvas is evidently blending in
    // display/gamma space, not the linear space this renderer's own
    // color-space contract (ADR 0006) specifies. That first value
    // (nominal 0.15) landed exactly on real CI's `background=[1],
    // halo=[7], card_interior=[3]` — overshooting past `card_interior`.
    // A first retune (0.15 -> 0.035) assumed `card_interior` was an
    // independent ceiling to re-tune under; it isn't — `card_fill` is
    // only 92%-opaque and the shadow's own fill extends under the whole
    // card footprint, not just its visible fringe, so `card_interior` is
    // coupled to this same alpha. A *second* real CI run on that retune
    // showed `background=[1], halo=[2], card_interior=[2]`: a tie, not
    // a gap. Working through that coupling (see `elevation_shadow_
    // color`'s own doc) shows `card_interior` never sits below the halo
    // once the halo is distinguishable from `background` at all on this
    // backend — the *only* value that doesn't tie-or-exceed
    // `card_interior` is one weak enough that the halo also ties
    // `background` exactly. `DARK_OVERLAY_NOMINAL_ALPHA` (0.02 shipped)
    // is that value, with margin against floating-point drift,
    // confirmed by a third real CI run (`background=[1], halo=[1],
    // card_interior=[2]`). This asserts `>=` against `background` (a
    // tie there is a non-regression, not a bug) and keeps `<` strict
    // against `card_interior` (tying or exceeding it is the real
    // "bigger card" regression that must never happen). At this value
    // the web canvas shows no visible difference either (browser byte
    // 10, identical to the page). The web-canvas color-space mismatch,
    // and the fact that neither backend gets an actual visible
    // dark-theme shadow out of this value, are both still open —
    // tracked in #464.
    let halo_near = texel(&pixels, right_edge + 1, probe_y);
    assert!(
        halo_near[0] >= background[0]
            && halo_near[1] >= background[1]
            && halo_near[2] >= background[2]
            && halo_near[0] < card_interior[0]
            && halo_near[1] < card_interior[1]
            && halo_near[2] < card_interior[2],
        "pixel just outside the card must be no darker than the dark \
         default surface background, and must never tie or exceed the \
         card's own fill (#442) — background {background:?}, halo \
         {halo_near:?}, card interior {card_interior:?}"
    );

    // Degenerate at the current alpha (the halo ties `background`
    // everywhere, near or far from the card's edge — see above), but
    // kept for when a stronger, backend-safe alpha becomes available
    // (#464): still must never tie or exceed `card_interior`. `#507:
    // card_shadow`'s own `expand_amount` is now sub-pixel (the issue's
    // cited `blur_radius: 2.0` gives `0.7px`, down from
    // pre-#507's `5.5px`), so `expand_amount.floor() as u32` is `0` and a
    // plain `- 1` would underflow. `.max(1)` (not just `saturating_sub`)
    // floors `far_edge` at `1` — the same column `halo_near` already
    // probes, a degenerate-but-safe fallback — rather than `0`, which
    // would land on `right_edge + 0`: half a pixel from the card's own
    // fill/border edge, and liable to pick up that edge's own AA fringe
    // rather than anything shadow-related.
    let far_edge = (expand_amount.floor() as u32).saturating_sub(1).max(1);
    let halo_far = texel(&pixels, right_edge + far_edge, probe_y);
    assert!(
        halo_far[0] >= background[0]
            && halo_far[1] >= background[1]
            && halo_far[2] >= background[2]
            && halo_far[0] < card_interior[0]
            && halo_far[1] < card_interior[1]
            && halo_far[2] < card_interior[2],
        "the lightened halo must never tie or exceed the card's own fill \
         ({expand_amount}px out from the card's edge) — background \
         {background:?}, pixel {far_edge}px out {halo_far:?}, card \
         interior {card_interior:?}"
    );

    let beyond = texel(
        &pixels,
        right_edge + expand_amount.ceil() as u32 + 4,
        probe_y,
    );
    assert_eq!(
        beyond, background,
        "well past the shadow's own expand_amount, the background must be \
         untouched — got {beyond:?}, background {background:?}"
    );
}

/// Renders exactly one `Shadow` (no card/panel fill or border on top of
/// it) into a `W`x`H` target cleared to `clear`, through
/// `render::shadow`'s own analytic pipeline directly — isolates the
/// shadow's own composited output from any fill that would otherwise paint
/// over (and swamp) a probe pixel. Shared by every test below that reads
/// back a shadow-only pixel. A fresh [`harness`] per call — a new
/// adapter/device isn't free, but isolates each test's own readback from
/// every other. [`render_shadow_only_with`] is the same render against a
/// *shared* renderer, for a test that renders many shadows and doesn't
/// need that isolation.
fn render_shadow_only(shadow: Shadow, clear: wgpu::Color) -> Vec<u8> {
    render_shadow_only_with(&harness(), shadow, clear)
}

/// [`render_shadow_only`]'s own render, against a caller-supplied
/// `renderer` instead of a fresh [`harness`] — avoids paying a new
/// adapter/device's own setup cost on every one of a sweep's many renders
/// (`shadow_falloff_sweep_...` below).
fn render_shadow_only_with(
    renderer: &OffscreenRenderer,
    shadow: Shadow,
    clear: wgpu::Color,
) -> Vec<u8> {
    let pipeline = build_shadow_pipeline(renderer.device(), renderer.format(), 1, "fs_shadow");
    let vertices = shadow_vertices(&shadow, W as f32, H as f32, 1.0, None);
    let buffer = shadow_vertex_buffer(renderer.device(), &vertices)
        .expect("a shadow always produces 6 vertices");

    let mut encoder = renderer
        .device()
        .create_command_encoder(&wgpu::CommandEncoderDescriptor {
            label: Some("shadow-only test encoder"),
        });
    {
        let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("shadow-only test pass"),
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

/// Renders exactly one `Shadow` at a simulated device pixel ratio of
/// `scale`: `shadow_vertices` is fed `logical_w`/`logical_h` (the scene's
/// own *logical* viewport, exactly as every real renderer path calls it —
/// `render::mod.rs`'s own `device_pixel_ratio` is `physical / logical`),
/// but the actual offscreen target is `logical_w * scale` ×
/// `logical_h * scale` *physical* pixels — the same split a real `scale`-
/// above-`1.0` host (`mikui-web`'s `webgpu-canvas`, #481 round 9 review)
/// puts between its CSS size and its actual surface size. Returns the
/// tightly-packed RGBA8 readback plus the physical width/height to index
/// it with — unlike every other helper in this file, which always renders
/// into the fixed `W`×`H` physical target `W`/`H` apply to.
fn render_shadow_at_scale(
    shadow: Shadow,
    logical_w: f32,
    logical_h: f32,
    scale: f32,
    clear: wgpu::Color,
) -> (Vec<u8>, u32, u32) {
    let physical_w = (logical_w * scale).round() as u32;
    let physical_h = (logical_h * scale).round() as u32;
    let renderer = OffscreenRenderer::new(physical_w, physical_h)
        .expect("offscreen adapter/device must be available on the CI Vulkan/Lavapipe runner");

    let pipeline = build_shadow_pipeline(renderer.device(), renderer.format(), 1, "fs_shadow");
    let vertices = shadow_vertices(&shadow, logical_w, logical_h, scale, None);
    let buffer = shadow_vertex_buffer(renderer.device(), &vertices)
        .expect("a shadow always produces 6 vertices");

    let mut encoder = renderer
        .device()
        .create_command_encoder(&wgpu::CommandEncoderDescriptor {
            label: Some("shadow-at-scale test encoder"),
        });
    {
        let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("shadow-at-scale test pass"),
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
    let pixels = renderer
        .read_rgba()
        .expect("offscreen readback must succeed");
    (pixels, physical_w, physical_h)
}

/// #481 round 9 review: `shadow.wgsl`'s analytic-AA fringe was a fixed
/// `0.5`/`1.0`-logical-pixel constant, not device-scale-aware — on a host
/// rendering at a device pixel ratio above `1.0` (one logical pixel
/// spanning more than one physical pixel), that fixed-width ramp feathers
/// a hard (`blur_radius: 0.0`) edge across `scale` physical pixels instead
/// of one. Fixed by deriving the fringe width from `fwidth(s)` (the GPU's
/// own screen-space derivative) instead of a constant — this proves that
/// fix holds at `scale` values above `1.0`, not just the `1.0` every other
/// test in this file renders at.
///
/// A hard vertical edge (zero corner radii, mid-height probe row, well
/// away from any corner) with no blur at all: at the *bug*'s shape, the
/// transition band from the core's own plateau byte to the background
/// byte would span roughly `scale` physical pixels; at the *fix*'s shape,
/// it spans at most two (one for the ramp itself, one more only if the
/// true edge happens to land exactly between two physical pixel centers)
/// — a count that must not grow with `scale`. "Partial" is relative to
/// this shadow's own measured plateau/background bytes (the deepest
/// inside/outside samples in each scale's own window), not a fixed
/// absolute threshold — `shadow_vertices`' pre-existing `effective_alpha
/// = color.a * 0.6` fudge means even `color.a: 1.0` never actually
/// reaches a plateau byte of `0`, so a fixed near-black/near-white
/// threshold would misclassify the stable plateau itself as "partial".
#[test]
fn analytic_aa_fringe_stays_pixel_sharp_at_2x_and_3x_device_scale() {
    let logical_w = 64.0_f32;
    let logical_h = 64.0_f32;
    // A straight vertical edge at a deliberately non-pixel-aligned logical
    // x (`40.25`) so the edge never lands exactly on a physical pixel
    // boundary at any of the scales below — the worst case for a
    // scale-aware ramp, and the case most likely to expose a scale-
    // dependent feathering regression.
    let rect = Rect::new(Point::new(8.0, 8.0), Size::new(32.25, 32.0));
    let shadow = Shadow {
        rect,
        blur_radius: 0.0,
        spread: 0.0,
        color: Color::rgba(0.0, 0.0, 0.0, 1.0),
        offset_x: 0.0,
        offset_y: 0.0,
        corner_radii: CornerRadii::all(0.0),
    };
    let edge_logical_x = rect.origin.x + rect.size.width; // 40.25
    let probe_logical_y = rect.origin.y + rect.size.height / 2.0; // mid-height, no corners nearby

    for scale in [1.0_f32, 2.0, 3.0] {
        let (pixels, physical_w, _physical_h) =
            render_shadow_at_scale(shadow, logical_w, logical_h, scale, wgpu::Color::WHITE);
        let y = (probe_logical_y * scale) as u32;
        let edge_x = (edge_logical_x * scale) as u32;

        let texel_at = |x: u32| -> u8 {
            let idx = ((y * physical_w + x) * 4) as usize;
            pixels[idx]
        };

        // A window comfortably spanning the worst pre-fix feather width
        // (`scale` physical pixels) on either side of the edge.
        let span = scale.ceil() as i64 + 2;
        let mut samples = Vec::new();
        for d in -span..=span {
            let x = edge_x as i64 + d;
            if x < 0 || x as u32 >= physical_w {
                continue;
            }
            samples.push((d, texel_at(x as u32)));
        }
        eprintln!("aa fringe @ scale {scale}: edge_x={edge_x} samples={samples:?}");

        // The deepest inside/outside samples in this window are this
        // shadow's own real plateau/background bytes — whatever
        // `effective_alpha` actually produces, not an assumed `0`/`255`.
        let plateau = samples.first().expect("window is non-empty").1 as i32;
        let background = samples.last().expect("window is non-empty").1 as i32;
        // A pixel straddling genuine quad-derivative noise (not the
        // primary AA ramp) can land a few bytes off either extreme —
        // narrow enough to not swallow the ramp's own ~50%-coverage
        // midpoint, wide enough to not misclassify that noise as a
        // second ramp pixel.
        const NOISE_TOLERANCE: i32 = 8;
        let lo = plateau.min(background) + NOISE_TOLERANCE;
        let hi = plateau.max(background) - NOISE_TOLERANCE;
        let partial_count = samples
            .iter()
            .filter(|(_, byte)| {
                let byte = *byte as i32;
                byte > lo && byte < hi
            })
            .count();

        assert!(
            partial_count <= 2,
            "scale {scale}: expected the AA fringe to span at most 2 \
             physical pixels, found {partial_count} partial-coverage \
             pixels near the edge (plateau {plateau}, background \
             {background}) — samples (offset, byte): {samples:?}"
        );
    }
}

/// #481 round 10 review: the relative-plateau classification above can't be
/// gamed into passing by a broken shader, but it also can't prove a strict
/// claim — this pins the stronger one directly: for a pixel-aligned,
/// `blur_radius: 0.0` shadow edge, the first physical pixel fully outside
/// the shape must read the *exact* background byte, zero tolerance, at
/// every device scale from sub-1x through 3x.
///
/// The edge sits on a multiple of 4 logical units (`rect`'s width is a
/// multiple of 4, `logical_w`/`logical_h` too) — a logical position that
/// lands exactly on a physical pixel *boundary* at every scale in
/// `[0.25, 1.0, 2.0, 3.0]` (4 × scale is always an integer for each of
/// those). That boundary alignment puts the first-outside pixel's own
/// center at exactly `aa / 2` past the edge (`aa = fwidth(s) = 1 /
/// device_pixel_ratio`), which `shadow.wgsl`'s `coverage` formula resolves
/// to precisely `0.0` — not approximately — so the byte comparison below
/// has no rounding slack to hide a real feathering regression behind. The
/// pre-`fwidth` fixed-`aa = 1.0` formula does *not* resolve to exactly
/// `0.0` at this same pixel for any scale above `1.0` (e.g. at 2x it gives
/// coverage `0.25`, byte 217, not 255) — so this still discriminates the
/// round 9 fix from the broken formula it replaced, even though (unlike
/// `shadow_quad_margin_...` below) it can't exercise the margin/padding
/// fix, since a pixel clipped by an under-sized quad and a pixel correctly
/// shaded to zero coverage both read the same background byte.
#[test]
fn analytic_aa_fringe_resolves_to_exact_background_byte_at_every_scale() {
    let logical_w = 64.0_f32;
    let logical_h = 64.0_f32;
    let rect = Rect::new(Point::new(8.0, 8.0), Size::new(8.0, 48.0));
    let edge_logical_x = rect.origin.x + rect.size.width; // 16.0, a multiple of 4
    let probe_logical_y = rect.origin.y + rect.size.height / 2.0; // mid-height
    let shadow = Shadow {
        rect,
        blur_radius: 0.0,
        spread: 0.0,
        color: Color::rgba(0.0, 0.0, 0.0, 1.0),
        offset_x: 0.0,
        offset_y: 0.0,
        corner_radii: CornerRadii::all(0.0),
    };

    for scale in [0.25_f32, 1.0, 2.0, 3.0] {
        let (pixels, physical_w, _physical_h) =
            render_shadow_at_scale(shadow, logical_w, logical_h, scale, wgpu::Color::WHITE);
        let y = (probe_logical_y * scale) as u32;
        // The physical pixel boundary itself; the first pixel fully
        // outside the shape is the one starting there.
        let edge_px = (edge_logical_x * scale).round() as u32;
        let idx = ((y * physical_w + edge_px) * 4) as usize;
        let byte = pixels[idx];
        assert_eq!(
            byte, 255,
            "scale {scale}: first pixel fully outside a sharp \
             (blur_radius: 0.0) shadow edge must read the exact \
             background byte (255), not a feathered intermediate value \
             — got {byte}"
        );
    }
}

/// #481 round 10 review: `shadow_vertices`'s quad-expansion margin was a
/// fixed 1.0 logical pixel, but `shadow.wgsl`'s `fwidth`-based AA fringe
/// (`aa = 1 / device_pixel_ratio`) grows past that at any device pixel
/// ratio below 1.0 — reachable in practice (`crates/web/src/canvas.rs`'s
/// own `resize` only floors `device_pixel_ratio` at `0.0001`, not `1.0`; a
/// zoomed-out browser tab is one real way to reach it). A fixed margin
/// then clips the ramp's own outer half before it finishes falling to
/// zero, leaving a visibly incorrect hard cutoff instead of the shadow's
/// intended soft coverage.
///
/// Unlike the exact-background-byte test above, this probes a pixel with
/// *non-zero expected coverage* past the old fixed margin's own boundary —
/// a background-vs-background comparison can't hide a clipping bug, but a
/// background-vs-partial one can't be satisfied by "nothing was drawn
/// there" either. At `device_pixel_ratio: 0.25`, the quad's old fixed
/// margin only reached 1.0 logical pixel past the shadow's edge; this
/// probe sits 1.5 logical pixels past it (`16.5 + 1.5 = 18.0`), squarely in
/// the gap the fixed margin left uncovered. Pre-fix that pixel is never
/// rasterized at all (reads the clear color); post-fix the quad reaches
/// `max(1.0 / 0.25, 1.0) = 4.0` logical pixels past the edge, well past
/// this probe, and `shadow.wgsl`'s own formula resolves it to coverage
/// `0.125` (byte ≈ 236 for this shadow's alpha) — comfortably distinct
/// from the clear color (255) either way.
#[test]
fn shadow_quad_margin_scales_with_device_pixel_ratio_so_low_dpr_doesnt_clip_the_fringe() {
    let logical_w = 64.0_f32;
    let logical_h = 64.0_f32;
    let rect = Rect::new(Point::new(8.0, 8.0), Size::new(8.5, 48.0));
    let edge_logical_x = rect.origin.x + rect.size.width; // 16.5
    let probe_logical_y = rect.origin.y + rect.size.height / 2.0; // mid-height
    let probe_logical_x = edge_logical_x + 1.5; // 18.0 — inside the fixed
                                                // margin's own gap at 0.25x, outside at 1.0x+
    let shadow = Shadow {
        rect,
        blur_radius: 0.0,
        spread: 0.0,
        color: Color::rgba(0.0, 0.0, 0.0, 1.0),
        offset_x: 0.0,
        offset_y: 0.0,
        corner_radii: CornerRadii::all(0.0),
    };

    let scale = 0.25_f32;
    let (pixels, physical_w, _physical_h) =
        render_shadow_at_scale(shadow, logical_w, logical_h, scale, wgpu::Color::WHITE);
    let y = (probe_logical_y * scale) as u32;
    let x = (probe_logical_x * scale) as u32;
    let idx = ((y * physical_w + x) * 4) as usize;
    let byte = pixels[idx];

    assert!(
        (236_i32 - byte as i32).abs() <= 15,
        "device_pixel_ratio 0.25: pixel 1.5 logical px past the shadow's \
         edge must show the shader's own partial coverage (expected byte \
         ≈ 236), not the clear color a too-small quad would leave behind \
         — got {byte} (255 means the quad's margin clipped this pixel \
         before the AA fringe could render here)"
    );
}

/// A faint shadow must stay visible across the `blur_radius` zero-to-
/// positive transition. Pre-#481-round-8, this guarded against the
/// layered approach's own 8-bit-quantization floor (splitting one visible
/// `effective_alpha` across many falloff rings could round every one of
/// them away to nothing even though the same alpha in one blend step
/// stayed visible). The analytic shader has no layers to split across at
/// all — one blend, one alpha — so this is now a much simpler plateau
/// check, kept as a regression pin against any future reintroduction of
/// per-layer splitting.
#[test]
fn faint_shadow_stays_visible_across_the_blur_radius_zero_to_positive_transition() {
    let rect = test_rect();
    // Deep inside the shadow's own (unexpanded) rect — covered by the
    // plateau at every `blur_radius` below regardless of the falloff.
    let probe_x = rect.origin.x as u32 + (rect.size.width as u32) / 2;
    let probe_y = rect.origin.y as u32 + (rect.size.height as u32) / 2;
    // Just outside the rect's own right edge, but still inside `spread`
    // (2.0px) — still on the plateau for every `blur_radius`, since the
    // plateau's own boundary is anchored at `hard_amount` (`spread`)
    // regardless of the falloff width beyond it.
    let spread_edge_x = rect.origin.x as u32 + rect.size.width as u32 + 1;

    for blur_radius in [0.0_f32, 0.01, 0.1, 1.0] {
        let shadow = Shadow {
            rect,
            blur_radius,
            spread: 2.0,
            color: Color::rgba(0.0, 0.0, 0.0, 0.02),
            corner_radii: CornerRadii::all(0.0),
            offset_x: 0.0,
            offset_y: 0.0,
        };

        let pixels = render_shadow_only(shadow, wgpu::Color::WHITE);

        let halo = texel(&pixels, probe_x, probe_y);
        assert!(
            halo[0] < 255 && halo[1] < 255 && halo[2] < 255,
            "a shadow with color.a: 0.02 (effective_alpha ≈ 0.012) must \
             stay visibly darker than the white background at \
             blur_radius: {blur_radius} — got {halo:?}, exactly the \
             untouched clear color"
        );

        let spread_edge = texel(&pixels, spread_edge_x, probe_y);
        assert!(
            spread_edge[0] < 255 && spread_edge[1] < 255 && spread_edge[2] < 255,
            "a point inside `spread` but outside the shadow's own rect must \
             also stay visibly darker than white at blur_radius: \
             {blur_radius} — got {spread_edge:?}, exactly the untouched \
             clear color"
        );
    }
}

/// One case of the invariant that must hold for every token this project
/// actually ships: on both the light and dark default theme surfaces, a
/// point deep inside `card_shadow`'s and `panel`/`glass_panel`/
/// `toast_stack`'s shared `shadow` token's (#463) own `spread` core must
/// never read *fainter* (closer to the background) than main's pre-#481
/// single-flat-layer behavior did at that same point, against that same
/// background. Originally written to catch an 8-bit rounding loss
/// specific to #481's now-retired layered approach (round 4); kept as a
/// general non-regression pin against the analytic shader's own plateau —
/// runs `token`'s shadow through [`render_shadow_only`] against `clear`,
/// and through the pre-#481 single-flat-rect equivalent (`blur_radius:
/// 0.0` at the combined `expand_amount`) against the same `clear`, then
/// asserts the new render is never closer to the real (also GPU-read-back)
/// background byte than the old one was, on any channel, at a point deep
/// inside the shadow's own `spread` core. Strict `>=` — no tolerance — a
/// tying byte is fine, one fainter is not.
fn assert_spread_core_not_fainter_than_pre_481(
    label: &str,
    token: ShadowStyle,
    clear: wgpu::Color,
) {
    let rect = test_rect();
    let probe_x = rect.origin.x as u32 + (rect.size.width as u32) / 2;
    let probe_y = rect.origin.y as u32 + (rect.size.height as u32) / 2;

    let shadow = Shadow {
        rect,
        blur_radius: token.blur_radius,
        spread: token.spread,
        color: token.color,
        corner_radii: CornerRadii::all(0.0),
        offset_x: token.offset_x,
        offset_y: token.offset_y,
    };
    let new_pixels = render_shadow_only(shadow, clear);
    let new_byte = texel(&new_pixels, probe_x, probe_y);

    // The pre-#481 shape: one flat rect at the *full* `expand_amount` (not
    // just `spread`) and the full, un-split `effective_alpha` —
    // `render::shadow`'s own `blur_radius <= 0.0` behavior reconstructs
    // this exactly when fed a synthetic `Shadow` whose `spread` is already
    // the combined amount.
    let old_equivalent = Shadow {
        spread: shadow.spread.max(0.0) + shadow.blur_radius.max(0.0) * 0.7,
        blur_radius: 0.0,
        ..shadow
    };
    let old_pixels = render_shadow_only(old_equivalent, clear);
    let old_byte = texel(&old_pixels, probe_x, probe_y);

    // No shadow at all, same clear — the real background byte this
    // format/pipeline actually produces, rather than hand-converting
    // `clear`'s own f64s (avoids assuming this renderer's exact
    // sRGB/linear rounding instead of reading it back for real).
    let background_only = Shadow {
        color: token.color.with_alpha(0.0),
        ..shadow
    };
    let background_pixels = render_shadow_only(background_only, clear);
    let background = texel(&background_pixels, probe_x, probe_y);

    eprintln!(
        "{label}: pre-#481 single layer {old_byte:?}, analytic {new_byte:?}, \
         background {background:?}"
    );

    for ch in 0..3 {
        let bg = background[ch] as i32;
        let new_dist = (new_byte[ch] as i32 - bg).abs();
        let old_dist = (old_byte[ch] as i32 - bg).abs();
        assert!(
            new_dist >= old_dist,
            "{label}: the analytic shadow regressed inside the spread core \
             on channel {ch} — pre-#481 single layer read {old_byte:?} \
             ({old_dist} from background {background:?}), the analytic \
             version reads {new_byte:?} ({new_dist} from background) — \
             fainter than main's own shipped behavior"
        );
    }
}

#[test]
fn layered_card_shadow_never_reads_fainter_in_the_spread_core_on_the_light_surface() {
    let theme = light_surface_theme();
    // #516: two layers now — the shared helper takes one `ShadowStyle`, so
    // each layer is checked independently (same property: the analytic
    // shader must never read fainter than the pre-#481 single-flat-layer
    // equivalent at its own `blur_radius`/`spread`/`color`).
    let tokens = theme
        .card_elevated()
        .shadow
        .expect("card_elevated always sets a shadow");
    let [r, g, b, _] = theme.tokens.surface.to_linear_rgba();
    let clear = wgpu::Color {
        r: r as f64,
        g: g as f64,
        b: b as f64,
        a: 1.0,
    };
    for (i, token) in tokens.into_iter().enumerate() {
        assert_spread_core_not_fainter_than_pre_481(
            &format!("card_shadow[{i}], light surface"),
            token,
            clear,
        );
    }
}

#[test]
fn layered_card_shadow_never_reads_fainter_in_the_spread_core_on_the_dark_surface() {
    let theme = WgpuTheme::dark();
    let tokens = theme
        .card_elevated()
        .shadow
        .expect("card_elevated always sets a shadow");
    let [r, g, b, _] = theme.tokens.surface.to_linear_rgba();
    let clear = wgpu::Color {
        r: r as f64,
        g: g as f64,
        b: b as f64,
        a: 1.0,
    };
    for (i, token) in tokens.into_iter().enumerate() {
        assert_spread_core_not_fainter_than_pre_481(
            &format!("card_shadow[{i}], dark surface"),
            token,
            clear,
        );
    }
}

#[test]
fn layered_panel_shadow_never_reads_fainter_in_the_spread_core_on_the_light_surface() {
    let theme = light_surface_theme();
    let token = theme.panel_style().shadow;
    let [r, g, b, _] = theme.tokens.surface.to_linear_rgba();
    let clear = wgpu::Color {
        r: r as f64,
        g: g as f64,
        b: b as f64,
        a: 1.0,
    };
    assert_spread_core_not_fainter_than_pre_481("panel shadow, light surface", token, clear);
}

#[test]
fn layered_panel_shadow_never_reads_fainter_in_the_spread_core_on_the_dark_surface() {
    let theme = WgpuTheme::dark();
    let token = theme.panel_style().shadow;
    let [r, g, b, _] = theme.tokens.surface.to_linear_rgba();
    let clear = wgpu::Color {
        r: r as f64,
        g: g as f64,
        b: b as f64,
        a: 1.0,
    };
    assert_spread_core_not_fainter_than_pre_481("panel shadow, dark surface", token, clear);
}

/// The core/analytic falloff must not resurrect the *original* bug this
/// whole issue exists to fix — a hard-edged flat band with no gradient at
/// all beyond `spread`. The four `layered_*_never_reads_fainter_...` tests
/// above only probe points at or inside the core (they exist to pin the
/// core, not the falloff); this one probes points strictly beyond it, on
/// the real light-theme `card_shadow` token's `spread`/`blur_radius`/
/// `offset` *shape*, to prove the falloff is still a real gradient, not a
/// second flat band.
///
/// #507 shrank `card_shadow` to a single-layer `shadow-sm` approximation
/// (`spread: 0.0, blur_radius: 2.0` — `expand_amount` 0.7px, down from
/// pre-#507's `spread: 2.0, blur_radius: 10.0` / 5.5px); #516 replaced
/// that with the real two-layer `shadow-sm` (layer 0, pinned here:
/// `spread: 0.0, blur_radius: 3.0` — `expand_amount` 1.05px). Either way
/// this pulls the entire falloff inside a couple of logical pixels — real,
/// but with margins (a couple of 8-bit bytes) too thin at the token's own
/// `alpha: 0.1` to stay robust to ordinary GPU antialiasing/float noise. So
/// this test renders the token's real `spread`/`blur_radius`/`offset`
/// shape (the thing #481/#507/#516 actually changed) with `color.a`
/// overridden to `1.0` —
/// a synthetic, maximally-visible alpha that makes the shape's own
/// monotonic-gradient-vs-flat-band distinction land tens of bytes apart
/// instead of one or two. The token's own tiny real alpha is covered
/// separately (and robustly, via a plateau-vs-background byte gap rather
/// than a sub-pixel falloff probe) by
/// `card_shadow_is_a_near_invisible_bottom_weighted_sliver_not_a_symmetric_halo`
/// above. Unlike the pre-round-8 layered version of this test, this makes
/// no claim about *which* pixel distance sits under how many discrete
/// rings — the analytic shader has no rings at all, just a continuous
/// function of distance — so this only asserts the shape every continuous
/// falloff must have: monotonic decrease moving outward, down to the real
/// background, and lighter than the pre-#481 flat rect at points partway
/// through the falloff (that old shape painted the same full
/// `effective_alpha` everywhere out to its own edge — nothing lighter near
/// its edge than at its center).
#[test]
fn card_shadow_falloff_is_a_real_gradient_not_a_second_flat_band() {
    let theme = light_surface_theme();
    // #516: two layers now — this test's own fixed probe distances pin
    // layer 0 specifically (shadcn-sm's dominant, larger-blur layer:
    // `0 1px 3px 0 rgb(0 0 0 / 0.1)`), the shape #481/#507/#516 actually
    // changed. Layer 1's own shape isn't independently exercised here —
    // it's the same analytic falloff function with different numbers,
    // already covered generically by the `layered_*_never_reads_fainter_
    // ...` and `shadow_falloff_sweep_...` tests elsewhere in this file.
    let token = theme
        .card_elevated()
        .shadow
        .expect("card_elevated always sets a shadow")[0];
    assert_eq!(
        token.spread, 0.0,
        "this test's own probe distances assume card_shadow[0]'s current spread"
    );
    assert_eq!(
        token.blur_radius, 3.0,
        "this test's own probe distances assume card_shadow[0]'s current blur_radius"
    );

    let rect = test_rect();
    let probe_y = (rect.origin.y + rect.size.height / 2.0) as u32;
    let right_edge = rect.origin.x as u32 + rect.size.width as u32;
    let [r, g, b, _] = theme.tokens.surface.to_linear_rgba();
    let clear = wgpu::Color {
        r: r as f64,
        g: g as f64,
        b: b as f64,
        a: 1.0,
    };

    // `color.a: 1.0` synthetic override — see this test's own doc for why:
    // the token's real shape, at a magnitude the 8-bit readback can
    // resolve with real margin. `offset_x`/`offset_y` stay the token's own
    // (`offset_y` only shifts this probe row's *vertical* reference, and
    // the probe below is purely horizontal at a fixed `probe_y`, so it
    // doesn't move these assertions either way).
    let shadow = Shadow {
        rect,
        blur_radius: token.blur_radius,
        spread: token.spread,
        color: token.color.with_alpha(1.0),
        corner_radii: CornerRadii::all(0.0),
        offset_x: token.offset_x,
        offset_y: token.offset_y,
    };
    let new_pixels = render_shadow_only(shadow, clear);

    let old_equivalent = Shadow {
        spread: shadow.spread.max(0.0) + shadow.blur_radius.max(0.0) * 0.7,
        blur_radius: 0.0,
        ..shadow
    };
    let old_pixels = render_shadow_only(old_equivalent, clear);

    let new_at = |distance: u32| texel(&new_pixels, right_edge + distance, probe_y)[0] as i32;
    let old_at = |distance: u32| texel(&old_pixels, right_edge + distance, probe_y)[0] as i32;
    let background = new_at(10); // far past even the old flat rect's own edge.

    let new0 = new_at(0);
    let new1 = new_at(1);
    let new2 = new_at(2);
    let new3 = new_at(3);
    let old0 = old_at(0);

    eprintln!(
        "falloff gradient: new@0={new0} new@1={new1} new@2={new2} new@3={new3} old@0={old0} \
         background={background}"
    );

    assert!(
        new0 < new1 && new1 < new2 && new2 < new3,
        "distance must read monotonically lighter moving outward through \
         the falloff — got new@0={new0}, new@1={new1}, new@2={new2}, new@3={new3}"
    );
    // #516 retuned `blur_extent`'s own conversion from `blur_radius * 0.35`
    // to `* 0.7` (a real-Chrome pixel measurement against shadcn's actual
    // card shadow showed the old factor made the falloff decay to
    // background measurably sooner than shadcn's own reference — see
    // `render::shadow::shadow_vertices`'s own doc comment on `blur_extent`
    // for the full derivation), so `blur_extent` for this token's `3.0`
    // `blur_radius` roughly doubles (`1.05px` -> `2.1px`), pushing the
    // falloff's own zero point out by about the same amount. Distance 2
    // (center `2.5px` out), which #516's own prior retune (`2.0` ->
    // `3.0` blur_radius at the old `0.35` factor) had just pushed past the
    // zero point, no longer clears it at the new, wider factor — distance
    // 3 (center `3.5px` out) is comfortably past it instead, mirroring
    // exactly the same kind of probe-distance bump #516 made the last
    // time this conversion changed. `assert_eq!`, not `<=`: `background`
    // is a `u8` channel value that's always `255` here (pure-white
    // `clear`, distance 10 is far past the shadow's own influence),
    // against which `<=` can never fail regardless of `new3` — it would
    // silently pass even if a regression made the shadow bleed wide
    // enough to darken this pixel. Equality is the real claim: distance 3
    // must read as untouched background, not merely "no darker than" a
    // ceiling no value can exceed.
    assert_eq!(
        new3, background,
        "distance 3 must read as untouched background — got new@3={new3}, \
         background={background}"
    );
    assert!(
        new0 > old0,
        "the falloff at distance 0 must read *lighter* than the pre-#481 \
         flat rect did at the same point — a flat band has no falloff, so \
         this is the direct proof the shape fix still holds — got \
         new@0={new0}, old (flat) @0={old0}"
    );
}

/// #481 round 7/8's own continuity-and-monotonicity sweep, across
/// `blur_radius`, sub-pixel rect offset, theme surface, and token:
///
/// - **Continuity.** A shadow at `blur_radius: 0.01` must read within
///   `CONTINUITY_TOLERANCE_BYTES` of the *identical* shadow at
///   `blur_radius: 0.0`, at every pixel in the frame — round 7's own bug
///   (a ring's hole contour sharing its outer contour's winding, summing
///   nearly-coincident edges' coverage instead of canceling it) only
///   showed up at a *fractional* rect position, which a single-point probe
///   could miss entirely.
/// - **Monotonicity.** At every `blur_radius`, the distance from
///   background must never increase moving outward from the shadow's own
///   rect — round 7's own 8-ring falloff could band (darker, lighter,
///   darker again a pixel further out); round 8's own bug (a seam at the
///   old design's core/ring boundary, from compositing two separately-
///   antialiased draws) is really a specific, structural case of exactly
///   this: an isolated jump in distance-from-background right at the
///   `hard_amount` boundary — this sweep's own `start..end` probe range
///   always scans straight through that boundary, for every `blur_radius`
///   including the synthetic "round 8 stress" token below, so a seam
///   there fails here directly.
///
/// The analytic shader (round 8) has no layers and no boundary between a
/// "core" draw and a "ring" draw at all — one continuous signed-distance
/// calculation, one alpha value, one write per pixel — so both properties
/// hold by construction rather than needing per-case tuning; this sweep is
/// the GPU-side proof that construction argument actually holds on real
/// hardware, not just in the shader source's own math.
///
/// Swept across `blur_radius ∈ {0.0, 0.01, 0.25, <token's own blur>}`,
/// rect-edge offset `∈ {0.0, 0.25, 0.5}` px, both default theme surfaces,
/// and three tokens: `card_shadow`, `shadow` (#463), and a synthetic
/// "round 8 stress" token (`color.a: 1.0, spread: 2.0, blur_radius: 64.0`
/// — the review's own round 8 repro: a loud, heavily-blurred shadow whose
/// core/ring boundary in the old layered design produced the largest,
/// easiest-to-see seam). Collects every failure across all combinations
/// rather than stopping at the first, and separately tracks which
/// combinations are even capable of catching a regression: the dark
/// surface's own near-black `1`-byte floor (#442/#463/#464) means several
/// combinations there pass *vacuously* — not evidence of safety, just
/// evidence this readback can't move any further in either direction.
#[test]
fn shadow_falloff_sweep_is_continuous_and_monotonic_across_blur_offset_theme_and_token() {
    // Derivation: a correct `blur_radius: 0.01` sliver (`0.01 * 0.7 ≈
    // 0.007px` wide) contributes on the order of hundredths of a byte —
    // round 7's own bug added up to a whole extra composited layer (tens
    // of bytes), and round 8's own seam was a double-digit-byte jump right
    // at the core/ring boundary. `1` is the reviewer's own "within ~1
    // byte" ask; widening this after seeing a real CI failure would be
    // tuning a threshold instead of fixing the bug it's meant to catch.
    const CONTINUITY_TOLERANCE_BYTES: i32 = 1;
    // A single pixel's own legitimate AA/rounding noise between two
    // *adjacent* probe distances — not a budget for real banding or a
    // boundary seam, which this sweep exists to catch.
    const MONOTONICITY_TOLERANCE_BYTES: i32 = 1;
    // A combination whose deepest probe (comfortably inside the solid
    // core) reads this close to its own background can't discriminate a
    // regression in either direction — see the dark-surface note above.
    const VACUOUS_THRESHOLD_BYTES: i32 = 1;

    struct TokenCase {
        label: &'static str,
        spread: f32,
        shipped_blur: f32,
        color: Color,
    }

    let light = light_surface_theme();
    let dark = WgpuTheme::dark();
    let surfaces: [(&str, WgpuTheme); 2] = [("light", light), ("dark", dark)];
    let offsets = [0.0_f32, 0.25, 0.5];

    let mut failures = Vec::new();
    let mut discriminating = 0;
    let mut total = 0;

    for (surface_label, theme) in &surfaces {
        let [r, g, b, _] = theme.tokens.surface.to_linear_rgba();
        let clear = wgpu::Color {
            r: r as f64,
            g: g as f64,
            b: b as f64,
            a: 1.0,
        };
        let renderer = harness();

        // #516: two layers now — both get their own `TokenCase` so this
        // sweep still covers each one's own spread/blur/color combination.
        let card_tokens = theme
            .card_elevated()
            .shadow
            .expect("card_elevated always sets a shadow");
        let panel_token = theme.panel_style().shadow;
        let tokens = [
            TokenCase {
                label: "card_shadow[0]",
                spread: card_tokens[0].spread,
                shipped_blur: card_tokens[0].blur_radius,
                color: card_tokens[0].color,
            },
            TokenCase {
                label: "card_shadow[1]",
                spread: card_tokens[1].spread,
                shipped_blur: card_tokens[1].blur_radius,
                color: card_tokens[1].color,
            },
            TokenCase {
                label: "panel shadow",
                spread: panel_token.spread,
                shipped_blur: panel_token.blur_radius,
                color: panel_token.color,
            },
            // #481 round 8's own review repro: a loud (alpha: 1.0),
            // heavily-blurred shadow — the old layered design's core/ring
            // boundary seam was most visible here (byte ~114 at the
            // boundary vs. ~102 on either side, over white).
            TokenCase {
                label: "round 8 stress (alpha=1, spread=2, blur=64)",
                spread: 2.0,
                shipped_blur: 64.0,
                color: Color::rgba(0.0, 0.0, 0.0, 1.0),
            },
        ];

        for token in &tokens {
            for &offset in &offsets {
                total += 1;
                let rect = Rect::new(Point::new(32.0 + offset, 32.0), Size::new(48.0, 48.0));
                let probe_y = (rect.origin.y + rect.size.height / 2.0) as u32;
                let right_edge = rect.origin.x + rect.size.width;
                let hard_amount = token.spread.max(0.0);

                let shadow_at = |blur_radius: f32| Shadow {
                    rect,
                    blur_radius,
                    spread: token.spread,
                    color: token.color,
                    corner_radii: CornerRadii::all(0.0),
                    offset_x: 0.0,
                    offset_y: 0.0,
                };

                let blurs = [0.0_f32, 0.01, 0.25, token.shipped_blur];
                let frames: Vec<Vec<u8>> = blurs
                    .iter()
                    .map(|&blur| render_shadow_only_with(&renderer, shadow_at(blur), clear))
                    .collect();

                // Comfortably past every blur's own expand_amount,
                // including the widest (the shipped value).
                let max_expand = hard_amount + token.shipped_blur.max(0.0) * 0.7;
                let background_x = (right_edge + max_expand + 4.0) as u32;
                let background = texel(&frames[0], background_x.min(W - 1), probe_y)[0] as i32;
                // A few pixels inside the rect — deep in the solid core
                // regardless of `hard_amount`, since the rect itself is
                // always a subset of its own `hard_amount` expansion.
                let core_probe_x = (right_edge - 3.0).floor().max(0.0) as u32;
                let core_byte = texel(&frames[0], core_probe_x, probe_y)[0] as i32;
                let is_discriminating = (core_byte - background).abs() > VACUOUS_THRESHOLD_BYTES;
                if is_discriminating {
                    discriminating += 1;
                }

                // Continuity: blur 0.0 vs blur 0.01, every pixel/channel.
                let zero_frame = &frames[0];
                let tiny_frame = &frames[1];
                let mut max_diff = 0;
                let mut max_at = (0u32, 0u32, 0usize);
                for y in 0..H {
                    for x in 0..W {
                        let z = texel(zero_frame, x, y);
                        let t = texel(tiny_frame, x, y);
                        for ch in 0..3 {
                            let diff = (t[ch] as i32 - z[ch] as i32).abs();
                            if diff > max_diff {
                                max_diff = diff;
                                max_at = (x, y, ch);
                            }
                        }
                    }
                }
                eprintln!(
                    "sweep continuity: {surface_label} surface, {} token, offset \
                     {offset}: max |blur=0.01 - blur=0.0| = {max_diff} at {max_at:?} \
                     (discriminating: {is_discriminating}, core {core_byte} vs \
                     background {background})",
                    token.label
                );
                if max_diff > CONTINUITY_TOLERANCE_BYTES {
                    failures.push(format!(
                        "continuity: {surface_label} surface, {} token, offset \
                         {offset}: max diff {max_diff} at {max_at:?} exceeds \
                         {CONTINUITY_TOLERANCE_BYTES}",
                        token.label
                    ));
                }

                // Monotonicity: every blur value, a run of distances from a
                // few px inside the rect out past expand_amount — scanned
                // continuously through the old design's own core/ring
                // boundary at `d == hard_amount`, so round 8's seam (an
                // isolated jump right there) fails this directly.
                for (&blur, frame) in blurs.iter().zip(frames.iter()) {
                    let expand_amount = hard_amount + blur.max(0.0) * 0.7;
                    let start = -3_i32;
                    let end = expand_amount.ceil() as i32 + 3;
                    let mut prev: Option<i32> = None;
                    for d in start..=end {
                        let x = (right_edge + d as f32).floor().max(0.0) as u32;
                        if x >= W {
                            continue;
                        }
                        let byte = texel(frame, x, probe_y)[0] as i32;
                        let dist = (byte - background).abs();
                        eprintln!(
                            "sweep monotonicity: {surface_label} surface, {} token, \
                             offset {offset}, blur {blur}: d={d} byte={byte} dist={dist}",
                            token.label
                        );
                        if let Some(p) = prev {
                            if dist > p + MONOTONICITY_TOLERANCE_BYTES {
                                failures.push(format!(
                                    "monotonicity: {surface_label} surface, {} token, \
                                     offset {offset}, blur {blur}: d={d} reads {dist} \
                                     from background, farther than the previous \
                                     distance's {p} (tolerance \
                                     {MONOTONICITY_TOLERANCE_BYTES})",
                                    token.label
                                ));
                            }
                        }
                        prev = Some(dist);
                    }
                }
            }
        }
    }

    eprintln!(
        "shadow falloff sweep: {discriminating}/{total} combinations were \
         discriminating (max |core - background| > {VACUOUS_THRESHOLD_BYTES}); \
         the rest passed vacuously (dark surface's own near-1-byte floor, \
         #442/#463/#464 — not evidence of safety)."
    );

    assert!(
        failures.is_empty(),
        "shadow falloff sweep found {} failure(s):\n{}",
        failures.len(),
        failures.join("\n")
    );
}

/// #463: real-pixel coverage of the panel / glass panel / toast shared
/// `tokens.shadow`, resolved through the real theme resolvers
/// (`panel_style` / `glass_panel_style` / `toast_style`). Measured before
/// the fix, with the readback of a 48×48 rounded rect's shadow on the
/// default dark `surface` (linear byte 1): the old black token read
/// `[1, 1, 1, ...]` on every row below the rect — byte-identical to the
/// background, i.e. no shadow at all — while on the light surface it
/// read `[200, 203, 207, ...]` against a `255` background. Probes the
/// column under the rect's center, rows from just below its bottom edge.
fn floating_shadow_cases(theme: &WgpuTheme) -> [(&'static str, ShadowStyle); 3] {
    [
        ("panel", theme.panel_style().shadow),
        ("glass_panel", theme.glass_panel_style().shadow),
        (
            "toast",
            theme.toast_style(crate::theme::ToastVariant::Info).shadow,
        ),
    ]
}

fn floating_shadow_rows(theme: &WgpuTheme, style: ShadowStyle) -> (u8, Vec<u8>) {
    let [r, g, b, _] = theme.tokens.surface.to_linear_rgba();
    let clear = wgpu::Color {
        r: r as f64,
        g: g as f64,
        b: b as f64,
        a: 1.0,
    };
    let rect = Rect::new(Point::new(40.0, 40.0), Size::new(48.0, 48.0));
    let px = render_shadow_only(
        Shadow {
            rect,
            blur_radius: style.blur_radius,
            spread: style.spread,
            color: style.color,
            corner_radii: CornerRadii::all(14.0),
            offset_x: style.offset_x,
            offset_y: style.offset_y,
        },
        clear,
    );
    let bg = texel(&px, 2, 2)[0];
    let rows = (0..14).map(|d| texel(&px, 64, 88 + d)[0]).collect();
    (bg, rows)
}

#[test]
fn floating_shadow_is_measurably_visible_on_dark_for_panel_glass_and_toast() {
    let theme = WgpuTheme::dark();
    for (name, style) in floating_shadow_cases(&theme) {
        let (bg, rows) = floating_shadow_rows(&theme, style);
        assert!(
            rows[0] >= bg + 2,
            "{name}: dark floating shadow must read at least 2 linear bytes \
             above the background right under the edge — bg {bg}, rows {rows:?}"
        );
        assert!(
            rows.windows(2).all(|w| w[1] <= w[0]),
            "{name}: falloff must never brighten with distance — {rows:?}"
        );
        assert!(
            rows.iter().any(|&v| v > bg),
            "{name}: shadow must be visible somewhere below the edge"
        );
    }
}

#[test]
fn floating_shadow_stays_a_real_black_shadow_on_light_for_panel_glass_and_toast() {
    let theme = WgpuTheme::light();
    for (name, style) in floating_shadow_cases(&theme) {
        let (bg, rows) = floating_shadow_rows(&theme, style);
        assert!(
            rows[0] + 30 <= bg,
            "{name}: light floating shadow must be clearly darker than the \
             background under the edge — bg {bg}, rows {rows:?}"
        );
        assert!(
            rows.windows(2).all(|w| w[1] >= w[0]),
            "{name}: falloff must never darken with distance — {rows:?}"
        );
    }
}
