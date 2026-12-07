//! Pixel-level regression test for `NodeKind::Card`'s elevation shadow
//! (#430).
//!
//! #417 (issue #415) proved `card_elevated()` pushes a `Shadow`/`VectorPath`
//! primitive into the scene (`theme.rs`'s `card_elevated_adds_the_card_
//! shadow_token_and_nothing_else`, `walker.rs`'s `card_node_paints_the_
//! elevation_shadow`) — but neither test reads back a single rasterized
//! pixel, so a shadow that reaches the GPU command stream but paints too
//! thin or too transparent a band to read as a shadow would still pass
//! both. #430 found exactly that: walking the real `examples/shadcn-parity`
//! fixture and reading back actual canvas pixels (native `OffscreenRenderer`
//! here; a real headless-Chrome screenshot of the `webgpu-canvas` pane
//! during that investigation) showed `card_shadow`'s pre-#430 tokens
//! (`blur_radius: 6.0, spread: 0.0, alpha: 0.3`) painting a real, if
//! near-invisible, 2.1px-wide band — present in the scene and on the GPU
//! command stream (ruling out a lane-specific "never reaches the render
//! pass" gap, `default` vs `slug` alike), just too subtle to read as a
//! shadow. `theme.rs`'s `card_shadow` token doc now carries the fix and the
//! exact pixel evidence; this test pins the GPU-visible result of that fix
//! so a future edit can't silently shrink it back down.
//!
//! Renders the real `components::card` entry point (not a hand-built
//! `Shadow`/`PlacedVectorPath`) with `WgpuTheme::default().card_elevated()`
//! — the same style `walker.rs`'s `render_card` resolves for a real `Card`
//! node — through #106's offscreen Lavapipe harness, over a white clear (the
//! light-theme contrast case `examples/shadcn-parity`'s own
//! `canvas_demo::light_theme` paints, and the one where #430's fix is
//! actually measurable — see `card_shadow`'s own doc comment for why the
//! dark default's near-black `surface` makes a *black* shadow a much weaker
//! signal no matter the alpha).
//!
//! #442 adds the dark-theme counterpart: `WgpuTheme::card_elevated` now
//! re-derives the shadow's color from `surface`'s own luma
//! (`theme.rs`'s `elevation_shadow_color`), so
//! `card_shadow_is_a_measurably_lighter_halo_on_the_dark_default_surface`
//! clears to the real dark `surface` color and asserts the halo sits
//! strictly between the background and `card_fill`'s own tone — see that
//! test's own doc comment for a real CI failure this first surfaced: the
//! web canvas measurement #442's alpha was originally tuned against
//! turned out to be blending in sRGB space rather than this renderer's
//! documented linear contract, so that first value overshot badly on
//! this harness's genuinely linear blend. The alpha actually shipped was
//! re-derived analytically from this harness's own real readback instead
//! (see `elevation_shadow_color`'s doc) — the underlying web-canvas
//! color-space mismatch is still open, tracked in #464, just no longer
//! blocking this specific test.
//!
//! Dual-gated like [`super::card_vector_gpu`] (`gpu-tests` + `slug`).

use super::offscreen::OffscreenRenderer;
use super::{scene_vector_paths, vector_path_paints, INTERMEDIATE_FORMAT};
use crate::components;
use crate::theme::WgpuTheme;
use crate::types::{Color, Point, Rect, Scene, Size};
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

/// Renders the real `components::card` entry point with `theme.card_elevated()`
/// over `clear`. Shared by the light-theme (#430) and dark-theme (#442)
/// pixel tests below — only the background clear color differs between the
/// two.
fn render_real_card_elevated(theme: &WgpuTheme, rect: Rect, clear: wgpu::Color) -> Vec<u8> {
    let style = theme.card_elevated();
    assert!(
        style.shadow.is_some(),
        "card_elevated() must always set a shadow (#415) — this test's whole premise"
    );

    let mut scene = Scene::new(Size::new(W as f32, H as f32));
    components::card(&mut scene, rect, style);
    let paths = scene_vector_paths(&scene.primitives);
    assert_eq!(
        paths.len(),
        3,
        "an elevated card must emit the shadow path plus its own fill + border paths (#415)"
    );
    let paints = vector_path_paints(&paths);

    let renderer = harness();
    let mut encoder = renderer
        .device()
        .create_command_encoder(&wgpu::CommandEncoderDescriptor {
            label: Some("card-shadow-vector test encoder"),
        });
    {
        let adapter = SlugAdapter::new(renderer.device(), renderer.format(), 1);
        let prepared = adapter
            .prepare_path_paints(
                renderer.device(),
                renderer.queue(),
                [W as f32, H as f32],
                1.0,
                &paints,
            )
            .expect("an elevated card's shadow + fill + border must produce drawable geometry");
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
        adapter.draw(&mut pass, &prepared);
    }
    renderer.queue().submit(Some(encoder.finish()));
    renderer
        .read_rgba()
        .expect("offscreen readback must succeed")
}

/// `WgpuTheme::default()` is the *dark* palette (`surface` near-black) —
/// #442 made `card_elevated()`'s shadow color depend on `surface`'s own
/// luma, so a light-theme pixel test can no longer reuse `default()` as a
/// stand-in the way it could when the shadow was always a static black
/// literal. Mirrors `examples/shadcn-parity`'s own `canvas_demo::
/// light_theme` (only the one field this derivation reads).
fn light_surface_theme() -> WgpuTheme {
    let mut theme = WgpuTheme::default();
    theme.tokens.surface = Color::rgba(0.98, 0.98, 0.97, 1.0);
    theme
}

fn render_real_card_to_white(rect: Rect) -> Vec<u8> {
    // White, not black: the light-theme contrast case — see the module doc
    // for why this is the one where #430's fix is actually measurable.
    render_real_card_elevated(&light_surface_theme(), rect, wgpu::Color::WHITE)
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

/// #430: a pixel just outside the card's own rect, in its shadow halo, must
/// be *measurably* darker than the white clear — not merely nonzero (a
/// single antialiased fringe pixel would already satisfy "nonzero" and is
/// exactly the near-invisible pre-#430 shape) — and that darkened band must
/// span a real, multi-pixel width matching `card_shadow`'s own
/// `expand_amount = spread + blur_radius * 0.35` (`tessellate_shadow`'s
/// formula, which `components::shadow::emit_shadow`'s `slug` arm reuses
/// verbatim), not just the 1-2px a corner-arc's own anti-aliasing would
/// produce on its own with no shadow at all.
#[test]
fn card_shadow_paints_a_measurable_multi_pixel_halo() {
    let rect = test_rect();
    // A light `surface` (#442 made the derived shadow color depend on it) —
    // `WgpuTheme::default()` is the *dark* palette and would now resolve to
    // the other (white-overlay) branch, defeating this test's "black
    // shadow over a light surface" premise.
    let theme = light_surface_theme();
    let shadow = theme
        .card_elevated()
        .shadow
        .expect("card_elevated always sets a shadow");

    let expand_amount = shadow.spread.max(0.0) + shadow.blur_radius.max(0.0) * 0.35;
    // The regression floor itself: #430's fix must not get silently
    // whittled back down toward the pre-#430 2.1px/0.18-effective-alpha
    // shape (near-invisible in practice — see `card_shadow`'s own doc
    // comment for the exact pre-#430 numbers this guards against).
    assert!(
        expand_amount >= 4.0,
        "card_shadow's expand_amount regressed toward #430's pre-fix width \
         (now {expand_amount}px) — see theme.rs's card_shadow doc comment"
    );
    let effective_alpha = shadow.color.a * 0.6;
    assert!(
        effective_alpha >= 0.19,
        "card_shadow's effective alpha regressed toward #430's pre-fix \
         opacity (now {effective_alpha}) — see theme.rs's card_shadow doc \
         comment"
    );

    let pixels = render_real_card_to_white(rect);
    let right_edge = rect.origin.x as u32 + rect.size.width as u32; // 80
    let probe_y = (rect.origin.y + rect.size.height / 2.0) as u32; // 56, away from any corner arc

    // One pixel outside the card's own fill: squarely inside the shadow
    // halo on every build this floor assertion above allows, since
    // `expand_amount >= 4.0` covers it with room to spare.
    let halo_near = texel(&pixels, right_edge + 1, probe_y);
    assert!(
        halo_near[0] < 230 && halo_near[1] < 230 && halo_near[2] < 230,
        "pixel just outside the card must be measurably darker than the \
         white background (#430) — got {halo_near:?}, expected every \
         channel below 230"
    );

    // The width floor itself: `expand_amount - 1` pixels out must still be
    // inside the halo (not back to background) — a single-pixel AA fringe
    // around the card's own opaque fill edge cannot satisfy this on its
    // own, since that fringe is 1px wide regardless of the shadow.
    let far_edge = expand_amount.floor() as u32 - 1;
    let halo_far = texel(&pixels, right_edge + far_edge, probe_y);
    assert!(
        halo_far[0] < 250 && halo_far[1] < 250 && halo_far[2] < 250,
        "the shadow halo must span its own full expand_amount ({expand_amount}px), \
         not just a thin AA fringe at the card's edge — pixel {far_edge}px \
         out is still white-ish: {halo_far:?}"
    );

    // Comfortably past the expanded shadow rect: back to the clear white,
    // proving the halo doesn't bleed further than `expand_amount` predicts.
    let beyond = texel(
        &pixels,
        right_edge + expand_amount.ceil() as u32 + 4,
        probe_y,
    );
    assert_eq!(
        beyond,
        [255, 255, 255, 255],
        "well past the shadow's own expand_amount, the background must be \
         untouched — got {beyond:?}"
    );
}

/// #442: the dark default theme's `surface` is near-black
/// (`rgb(10, 10, 10)`) — a black shadow over it is structurally
/// invisible no matter how opaque (see `theme.rs`'s `card_shadow` doc and
/// `elevation_shadow_color`), so `card_elevated()` must now resolve to a
/// **lighter**-than-background overlay there. Mirrors
/// `card_shadow_paints_a_measurable_multi_pixel_halo` exactly, but clears
/// to the real `WgpuTheme::default()` `surface` color instead of white,
/// and asserts the halo is measurably *lighter*, not darker.
#[test]
fn card_shadow_is_a_measurably_lighter_halo_on_the_dark_default_surface() {
    let rect = test_rect();
    let theme = WgpuTheme::default();
    let shadow = theme
        .card_elevated()
        .shadow
        .expect("card_elevated always sets a shadow");
    assert!(
        shadow.color.r > 0.5 && shadow.color.g > 0.5 && shadow.color.b > 0.5,
        "card_elevated()'s shadow must resolve to a light overlay against \
         the dark default surface (#442) — got {:?}",
        shadow.color
    );

    let expand_amount = shadow.spread.max(0.0) + shadow.blur_radius.max(0.0) * 0.35;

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
    // capture of the WebGPU canvas pane (landing the halo at on-screen
    // byte 16 between `surface`'s byte 10 and `card_fill`'s byte ~22-23
    // there) — but that measurement turned out NOT to be trustworthy
    // evidence for this harness, or for a genuinely linear-blending
    // backend in general: the browser numbers matched a naive sRGB-space
    // composite of the *linear* alpha `elevation_shadow_color` computes,
    // to the byte, across the entire tuning sweep — i.e. the web canvas
    // is evidently blending in display/gamma space, not the linear space
    // this renderer's own color-space contract (ADR 0006) specifies. That
    // first value (nominal alpha 0.15) overshot past `card_interior` on
    // this harness's genuinely-linear readback (real CI numbers:
    // background byte 1, card_interior byte 3, halo byte 7).
    //
    // `elevation_shadow_color`'s `DARK_OVERLAY_NOMINAL_ALPHA` (0.035
    // shipped) was re-derived analytically from that real CI blend
    // equation instead of guessed again — see its own doc comment. It
    // lands this harness's halo at raw byte 2, strictly between
    // `background`'s byte 1 and `card_interior`'s byte 3, at the cost of
    // a much weaker effect on the (apparently sRGB-blending) web canvas.
    // The underlying web-canvas color-space mismatch is still open,
    // tracked in #464 — this value is a real, verified fix for *this*
    // harness's linear path, not a resolution of that mismatch.
    let halo_near = texel(&pixels, right_edge + 1, probe_y);
    assert!(
        halo_near[0] > background[0]
            && halo_near[1] > background[1]
            && halo_near[2] > background[2]
            && halo_near[0] < card_interior[0]
            && halo_near[1] < card_interior[1]
            && halo_near[2] < card_interior[2],
        "pixel just outside the card must sit strictly between the dark \
         default surface background and the card's own fill (#442) — \
         background {background:?}, halo {halo_near:?}, card interior \
         {card_interior:?}"
    );

    let far_edge = expand_amount.floor() as u32 - 1;
    let halo_far = texel(&pixels, right_edge + far_edge, probe_y);
    assert!(
        halo_far[0] > background[0]
            && halo_far[1] > background[1]
            && halo_far[2] > background[2]
            && halo_far[0] < card_interior[0]
            && halo_far[1] < card_interior[1]
            && halo_far[2] < card_interior[2],
        "the lightened halo must span its own full expand_amount \
         ({expand_amount}px), not just a thin AA fringe at the card's edge \
         — background {background:?}, pixel {far_edge}px out {halo_far:?}, \
         card interior {card_interior:?}"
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
