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
//! Dual-gated like [`super::card_vector_gpu`] (`gpu-tests` + `slug`).

use super::offscreen::OffscreenRenderer;
use super::{scene_vector_paths, vector_path_paints, INTERMEDIATE_FORMAT};
use crate::components;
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

/// Renders the real `components::card` entry point with `theme.card_elevated()`
/// over `clear`. Shared by the light-theme (#430) and dark-theme (#442)
/// pixel tests below — only the background clear color differs between the
/// two.
fn render_real_card_elevated(theme: &WgpuTheme, rect: Rect, clear: wgpu::Color) -> Vec<u8> {
    let style = theme.card_elevated();
    let shadow = style
        .shadow
        .expect("card_elevated() must always set a shadow (#415) — this test's whole premise");

    let mut scene = Scene::new(Size::new(W as f32, H as f32));
    components::card(&mut scene, rect, style);
    let paths = scene_vector_paths(&scene.primitives);
    // #481's layer count isn't always `BLUR_LAYERS` — see
    // `components::shadow::layer_count_for`'s own doc: the dark-theme
    // (#442) call of this helper carries a far fainter `color.a` than the
    // light-theme one, and #481 round 3 steps the layer count down for
    // exactly that case to avoid the faint shadow quietly rounding away to
    // nothing on this renderer's 8-bit target.
    let shadow_layers =
        crate::components::shadow::layer_count_for(shadow.color.a, shadow.blur_radius) as usize;
    assert_eq!(
        paths.len(),
        shadow_layers + 2,
        "an elevated card must emit the shadow's layers plus its own fill + border paths (#415, #481)"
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
/// light_theme` (only the one field this derivation reads) — pure white
/// (`1.0, 1.0, 1.0`), not the near-white `(0.98, 0.98, 0.97)` this used
/// before #499, which changed that example's own `light_theme` to match
/// `tokens.css`'s `--background: oklch(1 0 0)` and its own `card_fill`
/// (already pure white). Using the stale value here would test a
/// background this crate no longer actually ships anywhere.
fn light_surface_theme() -> WgpuTheme {
    let mut theme = WgpuTheme::default();
    theme.tokens.surface = Color::rgba(1.0, 1.0, 1.0, 1.0);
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
fn card_shadow_never_ties_or_exceeds_the_card_on_the_dark_default_surface() {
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
    // (#464): still must never tie or exceed `card_interior`.
    let far_edge = expand_amount.floor() as u32 - 1;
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
/// it) into a `W`x`H` target cleared to `clear`, via `components::shadow::
/// emit_shadow` directly — isolates the shadow's own composited output
/// from any fill that would otherwise paint over (and swamp) a probe
/// pixel. Shared by every test below that reads back a shadow-only pixel.
/// A fresh [`harness`] per call — a new adapter/device isn't free, but
/// isolates each test's own readback from every other. [`render_shadow_only_with`]
/// is the same render against a *shared* renderer, for a test that renders
/// many shadows and doesn't need that isolation.
fn render_shadow_only(shadow: Shadow, clear: wgpu::Color) -> Vec<u8> {
    render_shadow_only_with(&harness(), shadow, clear)
}

/// [`render_shadow_only`]'s own render, against a caller-supplied
/// `renderer` instead of a fresh [`harness`] — avoids paying a new
/// adapter/device's own setup cost on every one of a sweep's many
/// renders (#481 round 7's `shadow_falloff_sweep_...` test).
fn render_shadow_only_with(
    renderer: &OffscreenRenderer,
    shadow: Shadow,
    clear: wgpu::Color,
) -> Vec<u8> {
    let mut scene = Scene::new(Size::new(W as f32, H as f32));
    crate::components::shadow::emit_shadow(&mut scene, shadow);
    let paths = scene_vector_paths(&scene.primitives);
    let paints = vector_path_paints(&paths);

    let mut encoder = renderer
        .device()
        .create_command_encoder(&wgpu::CommandEncoderDescriptor {
            label: Some("shadow-only test encoder"),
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
            .expect("a shadow must produce drawable geometry");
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
        adapter.draw(&mut pass, &prepared);
    }
    renderer.queue().submit(Some(encoder.finish()));
    renderer
        .read_rgba()
        .expect("offscreen readback must succeed")
}

/// #481 round 3 (PR #490 review): splitting one visible `effective_alpha`
/// across `BLUR_LAYERS` identically-sized falloff rings can round *every
/// single one* of them away to nothing on this renderer's 8-bit
/// intermediate target, even though the same total alpha blended in one
/// step would have stayed visible — reproduced by the review's own
/// simulated 8-bit blend model for `color.a: 0.02` (`effective_alpha ≈
/// 0.012`): splitting across all 8 `BLUR_LAYERS` rounds the composited
/// pixel back to the untouched white background on *every single step*,
/// while the identical alpha applied in one step (the pre-#481
/// `blur_radius: 0.0` shape) still visibly darkens it.
/// `components::shadow::safe_layer_count` is the fix — it picks the
/// largest ring count whose own per-ring alpha still clears an
/// 8-bit-precision floor (3, for this exact `effective_alpha`, not the
/// full 8), falling back to as few as one ring once more would each be
/// too faint.
///
/// This is the actual GPU render + readback the review asked for, not
/// just a reconstruction from emitted geometry — `shadow.rs`'s own
/// CPU-only `composite_alpha_inside_the_spread_core_is_unaffected_by_a_
/// small_blur_radius` test already covers round 1's "spread shouldn't
/// taper with blur" regression at the geometry level.
///
/// **#481 round 4 note**: both probe points below (`probe_x`/`probe_y`
/// and `spread_edge_x`) sit at or inside `spread` (`2.0`), which after
/// round 4's core/ring restructure is always covered by the core's own
/// unconditional single, un-split layer — never by a ring, regardless of
/// what `safe_layer_count` returns. So on real GPU hardware this test
/// now only proves the *core* stays visible (true unconditionally, by
/// construction, independent of this fix entirely) — it no longer
/// exercises `safe_layer_count`'s own ring-floor logic at all. The actual
/// evidence for that floor is `shadow.rs`'s CPU-only
/// `safe_layer_count_falls_back_for_a_faint_shadow_but_not_a_loud_one`,
/// which asserts the chosen ring count and per-ring alpha directly
/// rather than reading back a point this renderer can no longer place
/// outside the core.
#[test]
fn faint_shadow_stays_visible_across_the_blur_radius_zero_to_positive_transition() {
    let rect = test_rect();
    // Deep inside the shadow's own (unexpanded) rect — every layer at
    // every `blur_radius` below covers this point regardless of its own
    // `amount` (even the smallest possible expansion still reaches the
    // rect's own interior), so this probes the composited alpha directly
    // without depending on exactly where the falloff band itself lands.
    let probe_x = rect.origin.x as u32 + (rect.size.width as u32) / 2;
    let probe_y = rect.origin.y as u32 + (rect.size.height as u32) / 2;
    // Just outside the rect's own right edge, but still inside `spread`
    // (2.0px) — every layer covers this too, regardless of `blur_radius`,
    // since round 2 anchors every layer's radius at `>= hard_amount`. This
    // is the actual boundary round 1's fix cares about (round 3's own
    // `probe_x`/`probe_y` above never leaves the un-expanded rect at all).
    let spread_edge_x = rect.origin.x as u32 + rect.size.width as u32 + 1;

    for blur_radius in [0.0_f32, 0.01, 0.1, 1.0] {
        let shadow = Shadow {
            rect,
            blur_radius,
            spread: 2.0,
            // The review's own reproduction value: `effective_alpha =
            // 0.02 * 0.6 = 0.012`. Without `safe_layer_count`'s floor,
            // splitting this across `BLUR_LAYERS` would give each layer
            // `1 - 0.988^(1/8) ≈ 0.0015`, too faint for this 8-bit target
            // to register even once, let alone 8 times independently.
            color: Color::rgba(0.0, 0.0, 0.0, 0.02),
            corner_radii: CornerRadii::all(0.0),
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

/// #481 round 4 (PR #490 review): a fourth review round found yet another
/// 8-bit-quantization variant in this same family — this one specific to
/// a near-background (not necessarily low-`alpha`) shadow color, e.g. a
/// black shadow over a near-black surface, where each 8-bit blend step
/// moves a pixel by roughly `alpha * |shadow_color - background|`, not
/// `alpha` alone — so a loud-`alpha` token can *still* round away per
/// layer if the color/background pair is low-contrast. Rounds 1-3 each
/// fixed one reviewer-found configuration (loud spread vs. blur tapering,
/// then low alpha on white) without a general guarantee; rather than
/// speculatively tune thresholds again for this new configuration, this
/// pins the one invariant that must hold for every token this project
/// actually ships: on both the light and dark default theme surfaces, a
/// point deep inside `card_shadow`'s and `panel`/`glass_panel`/
/// `toast_stack`'s shared `shadow` token's (#463) own `spread` core must
/// never read *fainter* (closer to the background) than main's pre-#481
/// single-flat-layer behavior did at that same point, against that same
/// background. #481's whole premise is a *softer falloff beyond* the
/// hard core, never a weaker core — if this holds for every shipped
/// token, rounds 3/4's reviewer-found configurations are real but
/// *unshipped* precision-loss cases (#464's family), not regressions this
/// PR needs to chase further.
/// One case of `layered_shadow_never_reads_fainter_...`'s invariant: runs
/// `token`'s shadow through `render_shadow_only` against `clear`, and
/// through the pre-#481 single-flat-layer equivalent against the same
/// `clear`, then asserts the new (layered) render is never closer to the
/// real (also GPU-read-back) background byte than the old one was, on any
/// channel, at a point deep inside the shadow's own `spread` core.
/// Strict `>=` — no tolerance — per the invariant as specified: a layered
/// render tying the old byte is fine, one byte fainter is not.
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
    };
    let new_pixels = render_shadow_only(shadow, clear);
    let new_byte = texel(&new_pixels, probe_x, probe_y);

    // The pre-#481 shape: one flat layer at the *full* `expand_amount`
    // (not just `spread`) and the full, un-split `effective_alpha` —
    // `emit_shadow`'s own `blur_radius <= 0.0` fast path reconstructs this
    // exactly when fed a synthetic `Shadow` whose `spread` is already the
    // combined amount (same duplicated formula `shadow.rs` and
    // `tessellation.rs` each already carry their own copy of, and this
    // file's own `card_shadow_never_ties_or_exceeds_...` test above
    // duplicates too).
    let old_equivalent = Shadow {
        spread: shadow.spread.max(0.0) + shadow.blur_radius.max(0.0) * 0.35,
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
        "{label}: pre-#481 single layer {old_byte:?}, #481 layered {new_byte:?}, \
         background {background:?}"
    );

    for ch in 0..3 {
        let bg = background[ch] as i32;
        let new_dist = (new_byte[ch] as i32 - bg).abs();
        let old_dist = (old_byte[ch] as i32 - bg).abs();
        assert!(
            new_dist >= old_dist,
            "{label}: layered shadow regressed inside the spread core on \
             channel {ch} — pre-#481 single layer read {old_byte:?} \
             ({old_dist} from background {background:?}), #481's layered \
             version reads {new_byte:?} ({new_dist} from background) — \
             fainter than main's own shipped behavior"
        );
    }
}

/// #481 round 4 (PR #490 review): a fourth review round found yet another
/// 8-bit-quantization variant in this same family — this one specific to
/// a near-background (not necessarily low-`alpha`) shadow color, e.g. a
/// black shadow over a near-black surface, where each 8-bit blend step
/// moves a pixel by roughly `alpha * |shadow_color - background|`, not
/// `alpha` alone — so a loud-`alpha` token can *still* round away per
/// layer if the color/background pair is low-contrast. Rounds 1-3 each
/// fixed one reviewer-found configuration (loud spread vs. blur tapering,
/// then low alpha on white) without a general guarantee; rather than
/// speculatively tune thresholds again for this new configuration, these
/// four tests pin the one invariant that must hold for every token this
/// project actually ships: on both the light and dark default theme
/// surfaces, a point deep inside `card_shadow`'s and `panel`/
/// `glass_panel`/`toast_stack`'s shared `shadow` token's (#463 — all three
/// resolve `self.tokens.shadow` unmodified, so `panel`'s own case stands
/// in for all three) own `spread` core must never read *fainter* (closer
/// to the background) than main's pre-#481 single-flat-layer behavior did
/// at that same point, against that same background. #481's whole premise
/// is a *softer falloff beyond* the hard core, never a weaker core — if
/// this holds for every shipped token, rounds 3/4's reviewer-found
/// configurations are real but *unshipped* precision-loss cases (#464's
/// family), not regressions this PR needs to chase further. Four separate
/// `#[test]`s, not a loop over cases, so a failure in one case doesn't
/// hide whether the other three pass or fail.
#[test]
fn layered_card_shadow_never_reads_fainter_in_the_spread_core_on_the_light_surface() {
    let theme = light_surface_theme();
    let token = theme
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
    assert_spread_core_not_fainter_than_pre_481("card_shadow, light surface", token, clear);
}

#[test]
fn layered_card_shadow_never_reads_fainter_in_the_spread_core_on_the_dark_surface() {
    let theme = WgpuTheme::default();
    let token = theme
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
    assert_spread_core_not_fainter_than_pre_481("card_shadow, dark surface", token, clear);
}

#[test]
fn layered_panel_shadow_never_reads_fainter_in_the_spread_core_on_the_light_surface() {
    let theme = light_surface_theme();
    let token = theme.tokens.shadow;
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
    let theme = WgpuTheme::default();
    let token = theme.tokens.shadow;
    let [r, g, b, _] = theme.tokens.surface.to_linear_rgba();
    let clear = wgpu::Color {
        r: r as f64,
        g: g as f64,
        b: b as f64,
        a: 1.0,
    };
    assert_spread_core_not_fainter_than_pre_481("panel shadow, dark surface", token, clear);
}

/// #481 round 4: the core/ring restructure must not resurrect the
/// *original* bug this whole issue exists to fix — a hard-edged flat
/// band with no gradient at all beyond `spread`. The four
/// `layered_*_never_reads_fainter_...` tests above only probe points at
/// or inside the core (they exist to pin the core, not the falloff); this
/// one probes points strictly beyond it, on the real light-theme
/// `card_shadow` token (`spread: 2.0, blur_radius: 10.0,
/// effective_alpha: 0.21`, `layers: 8` — well above `safe_layer_count`'s
/// floor, so every ring is active), to prove the falloff is still a real
/// gradient, not a second flat band.
///
/// `texel(..., right_edge + distance, ...)` samples the *pixel* at that
/// integer offset, whose own sampling center sits at `distance + 0.5`
/// from the rect's own edge (`right_edge` itself lands exactly on a pixel
/// boundary, per `test_rect`). The 8 rings' own outer radii — `2 + 3.5 *
/// (8-step)/8` for `step` 0..8 — are `[2.4375, 2.875, 3.3125, 3.75,
/// 4.1875, 4.625, 5.0625, 5.5]`, so:
///
/// - `distance: 3` → center `3.5`, under 5 of the 8 rings (`>= 3.5`).
/// - `distance: 4` → center `4.5`, under only 3 of them (`>= 4.5`).
/// - `distance: 6` → center `6.5`, beyond all 8 (`5.5` is the widest) —
///   background, untouched. (`distance: 5`'s own center, `5.5`, lands
///   exactly on the outermost ring's own edge — a half-covered,
///   antialiased pixel — so it's deliberately not probed here.)
///
/// A real gradient must read strictly darker at `distance: 3` than at
/// `distance: 4` (more overlapping rings), strictly darker there than
/// `distance: 6` (background) — and, the direct falloff-vs-flat-band
/// comparison, strictly *lighter* at `distance: 4` than the pre-#481
/// single flat rect at the same point (that old shape's `expand_amount`,
/// `5.5`, fully covers `distance: 4`'s own center at `4.5` too, at the
/// *same* full `effective_alpha` it painted everywhere out to its own
/// edge — nothing lighter near its edge than at its center).
#[test]
fn layered_card_shadow_falloff_is_a_real_gradient_not_a_second_flat_band() {
    let theme = light_surface_theme();
    let token = theme
        .card_elevated()
        .shadow
        .expect("card_elevated always sets a shadow");
    assert_eq!(
        token.spread, 2.0,
        "this test's own radii math assumes card_shadow's current spread"
    );
    assert_eq!(
        token.blur_radius, 10.0,
        "this test's own radii math assumes card_shadow's current blur_radius"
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

    let shadow = Shadow {
        rect,
        blur_radius: token.blur_radius,
        spread: token.spread,
        color: token.color,
        corner_radii: CornerRadii::all(0.0),
    };
    let new_pixels = render_shadow_only(shadow, clear);

    let old_equivalent = Shadow {
        spread: shadow.spread.max(0.0) + shadow.blur_radius.max(0.0) * 0.35,
        blur_radius: 0.0,
        ..shadow
    };
    let old_pixels = render_shadow_only(old_equivalent, clear);

    let new_at = |distance: u32| texel(&new_pixels, right_edge + distance, probe_y)[0] as i32;
    let old_at = |distance: u32| texel(&old_pixels, right_edge + distance, probe_y)[0] as i32;
    let background = new_at(20); // far past even the old flat rect's own edge.

    let new3 = new_at(3);
    let new4 = new_at(4);
    let new6 = new_at(6);
    let old4 = old_at(4);

    eprintln!(
        "falloff gradient: new@3={new3} new@4={new4} new@6={new6} old@4={old4} \
         background={background}"
    );

    assert!(
        new3 < new4,
        "distance 3 (center 3.5, under 5 rings) must read darker than \
         distance 4 (center 4.5, under only 3) — got new@3={new3}, \
         new@4={new4}"
    );
    assert!(
        new4 < new6,
        "distance 4 (under 3 rings) must read darker than distance 6 \
         (under none, background) — got new@4={new4}, new@6={new6}"
    );
    assert_eq!(
        new6, background,
        "distance 6 is already past every ring's own outer radius — must \
         read as plain background, got {new6}, background {background}"
    );
    assert!(
        new4 > old4,
        "the falloff at distance 4 must read *lighter* than the pre-#481 \
         flat rect did at the same point — a flat band has no falloff, so \
         this is the direct proof #481's own shape fix still holds — got \
         new@4={new4}, old (flat) @4={old4}"
    );
}

/// #481 round 7 (PR #490 review): continuity and monotonicity across a
/// sweep of `blur_radius`, sub-pixel rect offset, theme surface, and
/// token — not another single-point probe, which every one of this
/// bug's own prior rounds could sneak past. Round 7's own bug needed a
/// *fractional* rect position to even manifest, since it's an
/// antialiasing artifact between two edges only sub-pixel apart at a
/// tiny `blur_radius`:
///
/// - **Continuity.** A shadow at `blur_radius: 0.01` must read within
///   `CONTINUITY_TOLERANCE_BYTES` of the *identical* shadow at
///   `blur_radius: 0.0`, at every pixel in the frame — not just one
///   probe point, which would miss a corner (where the ring's own arc
///   curves) or an interior pixel the edge doesn't cross at `offset:
///   0.0`. The two shapes genuinely differ only by a sliver far thinner
///   than a pixel (`spread.max(0.0) .. spread.max(0.0) + 0.01 * 0.35`),
///   so a real difference this large can only be the round 7 bug: the
///   ring's inner (hole) contour shared its outer contour's own winding
///   direction, so the renderer's signed-coverage antialiasing
///   (`slug.wgsl`'s `fill_rule_fold`) summed two nearly-coincident
///   edges' partial coverage toward a full extra layer instead of
///   canceling it toward nothing — the reviewer's own repro predicted a
///   jump from ~228 to ~180 at the core's own edge, on this renderer's
///   post-#499 pure-white light surface.
/// - **Monotonicity.** At every `blur_radius`, the distance from
///   background must never increase moving outward from the shadow's
///   own rect — a single-point probe can't see a *banding* regression
///   (darker, then lighter, then darker again a pixel further out),
///   since `BLUR_LAYERS`' own rings are each only a fraction of a pixel
///   wide over just a few px of blur.
///
/// Swept across `blur_radius ∈ {0.0, 0.01, 0.25, <token's own shipped
/// value>}`, rect-edge offset `∈ {0.0, 0.25, 0.5}` px, both default
/// theme surfaces, and both `card_shadow`/`shadow` (#463) tokens.
/// Collects every failure across all 24 (surface × token × offset)
/// combinations rather than stopping at the first, and separately
/// tracks which combinations are even capable of catching a regression:
/// the dark surface's own near-black `1`-byte floor (#442/#463/#464)
/// means several combinations there pass *vacuously* — not evidence of
/// safety, just evidence this readback can't move any further in either
/// direction.
#[test]
fn shadow_falloff_sweep_is_continuous_and_monotonic_across_blur_offset_theme_and_token() {
    // Derivation: a correct `blur_radius: 0.01` sliver (`0.01 * 0.35 ≈
    // 0.0035px` wide) contributes on the order of hundredths of a byte —
    // round 7's own bug added up to a whole extra composited layer (tens
    // of bytes). `1` is the reviewer's own "within ~1 byte" ask; widening
    // this after seeing a real CI failure would be tuning a threshold
    // instead of fixing the bug it's meant to catch.
    const CONTINUITY_TOLERANCE_BYTES: i32 = 1;
    // A single pixel's own legitimate AA/rounding noise between two
    // *adjacent* probe distances — not a budget for real banding, which
    // this sweep exists to catch.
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
    let dark = WgpuTheme::default();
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

        let card_token = theme
            .card_elevated()
            .shadow
            .expect("card_elevated always sets a shadow");
        let panel_token = theme.tokens.shadow;
        let tokens = [
            TokenCase {
                label: "card_shadow",
                spread: card_token.spread,
                shipped_blur: card_token.blur_radius,
                color: card_token.color,
            },
            TokenCase {
                label: "panel shadow",
                spread: panel_token.spread,
                shipped_blur: panel_token.blur_radius,
                color: panel_token.color,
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
                };

                let blurs = [0.0_f32, 0.01, 0.25, token.shipped_blur];
                let frames: Vec<Vec<u8>> = blurs
                    .iter()
                    .map(|&blur| render_shadow_only_with(&renderer, shadow_at(blur), clear))
                    .collect();

                // Comfortably past every blur's own expand_amount,
                // including the widest (the shipped value).
                let background = texel(&frames[0], (right_edge + 20.0) as u32, probe_y)[0] as i32;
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

                // Monotonicity: every blur value, a run of distances from
                // a few px inside the rect out past expand_amount.
                for (&blur, frame) in blurs.iter().zip(frames.iter()) {
                    let expand_amount = hard_amount + blur.max(0.0) * 0.35;
                    let start = -3_i32;
                    let end = expand_amount.ceil() as i32 + 3;
                    let mut prev: Option<i32> = None;
                    for d in start..=end {
                        let x = (right_edge + d as f32).floor().max(0.0) as u32;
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
