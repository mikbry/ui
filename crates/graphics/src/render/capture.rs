//! Headless screenshot capture (#354): render an already-walked [`Scene`]
//! into #106's offscreen Lavapipe harness ([`OffscreenRenderer`]) — no
//! window, no display server — and read the result back as sRGB-encoded
//! RGBA8 bytes ready for `png::Encoder`. This is the automated capture
//! pipeline ADR 0006 ("Visual regression / screenshot diff infrastructure")
//! deferred, and that `examples/component-gallery`'s README told operators
//! to stand in for by hand with OS screenshot tools.
//!
//! Reuses, rather than re-implements, the two pipelines that already draw a
//! `Scene` without a windowed [`super::Renderer`]'s surface:
//!
//! - [`super::embedded::EmbeddedRenderer`] (#175/#234) for the triangle /
//!   bitmap-text / clip lanes (plus Slug under the `slug` feature) — built
//!   with [`super::embedded::EmbeddedColorSpace::Linear`] so it draws into
//!   the offscreen target's plain `Rgba8Unorm` exactly like the windowed
//!   path's linear intermediate, with no in-shader sRGB encode.
//! - `super::image`'s `Primitive::Image` pipeline (#196), which
//!   `EmbeddedRenderer::render_into` still documents as not wired in
//!   (#175/#234's own deferral) — drawn here in a second pass, loaded over
//!   the first, same multi-pass-over-one-view shape
//!   [`super::draw_pass_segment`] already uses to split a frame around a
//!   `Backdrop`.
//!
//! Both lanes draw in linear light, matching the windowed `Renderer`'s own
//! intermediate target; [`capture_scene_rgba`] applies the sRGB OETF
//! ([`crate::types::linear_to_srgb`]) on the CPU afterward, in place of the
//! windowed path's GPU present pass — there is no present pass here, and
//! that function's own doc comment names exactly this use ("this CPU copy
//! backs the round-trip unit tests and any headless encode").
//!
//! `Primitive::Backdrop` is not drawn (the same silent skip
//! `EmbeddedRenderer` already gives it) — no component this pipeline
//! captures today (#354: Button/Card/TextField/ScrollArea/Image) emits one.
//!
//! Image draws are **not** interleaved with the triangle lane's own scene
//! order (unlike the windowed `Renderer::render`, whose `lane_draws`
//! preserves paint order exactly) — every image draws in one pass after
//! every triangle/text draw. That's fine for every section this pipeline
//! captures today (no image overlaps other content); it's the one
//! simplification this headless path accepts rather than re-implementing
//! the full interleaved `LaneDraw` sequence `render()` builds.

use mikui_text::TextSystem;

use super::embedded::{EmbeddedColorSpace, EmbeddedRenderer};
use super::image::{build_image_pipeline_clip_masked, image_vertex_buffer, ImageTextures};
use super::offscreen::{OffscreenError, OffscreenRenderer};
use super::{
    apply_clip_mask_primitive, build_clip_mask_bind_group, build_clip_mask_bind_group_layout,
    empty_clip_mask, ClipMask,
};
use crate::render_command::{build_render_commands, classify_primitive, RenderCommand};
use crate::types::linear_to_srgb;
#[cfg(test)]
// Only reachable from `tests::gpu`'s own `use super::super::*;` glob (its
// bare `Rect::new(...)` calls resolve through this module's own
// namespace, not a direct import of their own) — unused, and warned as
// such, whenever `gpu-tests` is off and nothing else in `tests` (not
// `tests::gpu`) names `Rect` directly, same reasoning as this file's own
// `build_ui_pipeline`-style `#[cfg_attr(not(feature = "gpu-tests"), allow(dead_code))]` functions.
#[cfg_attr(not(feature = "gpu-tests"), allow(unused_imports))]
use crate::Rect;
use crate::{Primitive, Scene};

/// Render `scene` into `offscreen` and read back sRGB-encoded RGBA8 bytes
/// (tightly packed, `width * height * 4`), ready for `png::Encoder` with no
/// further color conversion.
///
/// `text_system` must be the same one the caller walked the `AppTree`
/// against (e.g. [`crate::WgpuApp::text_system`]) — the triangle lane's
/// bitmap-text tessellation measures and rasterizes glyphs through it, the
/// same contract [`super::Renderer::render`] has. `slug_font_id` must
/// likewise be the same `FontId` the caller selected on that text system
/// (e.g. via [`crate::WgpuApp::set_slug_font_id`]), or `None` to keep every
/// component's text on the bitmap lane; ignored entirely when this crate's
/// `slug` feature is off.
///
/// Clears to the library default theme's own `surface` (#549 follow-up
/// review: this crate's internal `default_theme_surface`, same default
/// [`super::Renderer::new`] now uses) before either lane draws, so a
/// capture's background matches what a real window shows underneath any
/// themed content. Pass an explicit `clear_color` via
/// [`capture_scene_rgba_with_slug_weights`] to match some other theme
/// instead.
pub fn capture_scene_rgba(
    offscreen: &OffscreenRenderer,
    scene: &Scene,
    text_system: &dyn TextSystem,
    slug_font_id: Option<mikui_text::FontId>,
) -> Result<Vec<u8>, OffscreenError> {
    capture_scene_rgba_with_slug_weights(
        offscreen,
        scene,
        text_system,
        slug_font_id,
        None,
        None,
        None,
    )
}

/// Bold/medium-aware sibling of [`capture_scene_rgba`] (#542) — otherwise
/// identical, but also selects [`EmbeddedRenderer::set_slug_font_bold`]/
/// [`EmbeddedRenderer::set_slug_font_medium`] before drawing, so a captured
/// scene whose walk resolved some runs to [`crate::types::FontWeight::Bold`]/
/// `Medium` (e.g. a Card title's `font-semibold`, or any themed Button's
/// always-medium label) renders through those registered faces instead of
/// falling back to `slug_font_id`'s own regular face for just those runs
/// the way [`capture_scene_rgba`] (bold/medium always `None`) does —
/// [`EmbeddedRenderer::set_slug_font_bold`]/[`EmbeddedRenderer::set_slug_font_medium`]'s
/// own doc comments spell out that same regular-face fallback.
/// `slug_font_id`'s own doc comment on the `text_system`/registration
/// contract applies identically to `slug_font_id_bold`/`slug_font_id_medium`.
///
/// `clear_color`: the sRGB color (linearized internally the same way
/// `offscreen`'s own clear color is elsewhere) `offscreen` clears to before
/// either lane draws, or `None` for [`capture_scene_rgba`]'s own default —
/// the library default theme's own `tokens.surface` (#549 follow-up
/// review: this used to fall back to this crate's unrelated, fixed,
/// theme-independent `native_clear_color` dark literal, which — once
/// `WgpuTheme::default()` became light — left a caller who captures
/// default-themed content and never overrides this with near-invisible
/// dark-on-dark text, the very bug the theme flip exists to fix). A
/// caller capturing a scene themed with something *other* than the
/// library default, that has no windowed/embedded "page" of its own
/// behind it (#542 — `examples/wgpu-screenshot`'s `shadcn-parity-screenshot`
/// binary) should still pass that active `WgpuTheme`'s own `tokens.surface`
/// (forced opaque) here explicitly: that's the one color a real browser
/// canvas pane's own page background and this capture can actually agree
/// on, so idle/disabled chrome dims and composites against the same
/// backdrop either path renders over, rather than some other theme's
/// surface color.
pub fn capture_scene_rgba_with_slug_weights(
    offscreen: &OffscreenRenderer,
    scene: &Scene,
    text_system: &dyn TextSystem,
    slug_font_id: Option<mikui_text::FontId>,
    slug_font_id_bold: Option<mikui_text::FontId>,
    slug_font_id_medium: Option<mikui_text::FontId>,
    clear_color: Option<crate::types::Color>,
) -> Result<Vec<u8>, OffscreenError> {
    let (width, height) = offscreen.size();
    let clear = clear_color.unwrap_or_else(super::default_theme_surface);
    let [r, g, b, a] = clear.to_linear_rgba();
    // #558 vibrancy review round 4's clear-path audit: `EmbeddedRenderer`
    // (below) draws into this same offscreen target via the same
    // `wgpu::BlendState::ALPHA_BLENDING` the windowed path uses, so this
    // clear is subject to the exact same contamination risk round 2's
    // Finding 1 fixed for `Renderer::set_clear_color` — a non-opaque
    // clear whose RGB isn't scaled by its own alpha leaks into any later
    // translucent draw. `encode_srgb_in_place` (below) un-premultiplies
    // before encoding (#558 round 5), so a caller passing `clear_color`
    // with `a < 1.0` — this function is public, external callers aren't
    // limited to the opaque-only callers in this repo today — now gets a
    // correct, undarkened result end to end, not just a correctly-
    // premultiplied-then-wrongly-encoded one.
    offscreen.clear(wgpu::Color {
        r: (r * a) as f64,
        g: (g * a) as f64,
        b: (b * a) as f64,
        a: a as f64,
    });

    let device = offscreen.device();
    let queue = offscreen.queue();
    let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
        label: Some("mikui-graphics Offscreen Capture Encoder"),
    });

    let mut embedded =
        EmbeddedRenderer::new(device, offscreen.format(), EmbeddedColorSpace::Linear);
    #[cfg(feature = "slug")]
    {
        embedded.set_slug_font(slug_font_id);
        embedded.set_slug_font_bold(slug_font_id_bold);
        embedded.set_slug_font_medium(slug_font_id_medium);
    }
    #[cfg(not(feature = "slug"))]
    {
        let _ = slug_font_id;
        let _ = slug_font_id_bold;
        let _ = slug_font_id_medium;
    }
    embedded.render_into(
        device,
        queue,
        &mut encoder,
        offscreen.view(),
        (width, height),
        scene,
        text_system,
    );

    draw_images(
        device,
        queue,
        &mut encoder,
        offscreen.view(),
        offscreen.format(),
        scene,
        width,
        height,
    );

    queue.submit(Some(encoder.finish()));
    let mut pixels = offscreen.read_rgba()?;
    encode_srgb_in_place(&mut pixels);
    Ok(pixels)
}

/// Draw every `Primitive::Image` in `scene` into `view`, loaded over
/// whatever [`capture_scene_rgba`]'s `EmbeddedRenderer` pass already drew —
/// see the module docs for why this is a second pass rather than
/// interleaved with the triangle lane. A no-op (no pass even opened, no
/// pipeline even built) when `scene` carries no `Image` primitive.
#[allow(clippy::too_many_arguments)] // every argument is load-bearing, borrowed capture state — same escape hatch `super::draw_pass_segment` and `EmbeddedRenderer::render_into` already use.
fn draw_images(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    encoder: &mut wgpu::CommandEncoder,
    view: &wgpu::TextureView,
    format: wgpu::TextureFormat,
    scene: &Scene,
    target_width: u32,
    target_height: u32,
) {
    if !scene
        .primitives
        .iter()
        .any(|p| matches!(p, Primitive::Image(_)))
    {
        return;
    }

    let mut image_textures = ImageTextures::new(device);
    let clip_mask_layout = build_clip_mask_bind_group_layout(device);
    let pipeline = build_image_pipeline_clip_masked(
        device,
        format,
        1,
        image_textures.bind_group_layout(),
        "fs_image_clip_masked",
        &clip_mask_layout,
    );
    let device_pixel_ratio = target_width as f32 / scene.viewport.width.max(1.0);
    // The clip scissor's own y-axis ratio (#374 review follow-up round 3)
    // — see `super::scissor_box_from_edges`'s doc comment for why reusing
    // `device_pixel_ratio` (width-derived) for the y-axis drifts from
    // where content actually lands once `target_width`/`target_height`
    // carry independent rounding.
    let device_pixel_ratio_y = target_height as f32 / scene.viewport.height.max(1.0);

    // Recompute the clip stack from the same `Clip` commands the triangle
    // lane's own pass already consumed — the two passes derive it
    // independently from the same deterministic primitive stream, so there
    // is nothing to share between them.
    let commands = build_render_commands(&scene.primitives, classify_primitive);
    let mut clip_stack: Vec<super::PhysEdges> = Vec::new();
    let mut clip_logical_stack: Vec<super::LogicalEdges> = Vec::new();
    // #511: the rounded-clip-mask counterpart to `clip_stack` above — see
    // `super::Renderer::render`'s own `mask_stack` for the split
    // rationale (rectangle containment vs. rounding tracked separately).
    let mut mask_stack: Vec<ClipMask> = Vec::new();
    // #267: mirrors `Renderer::render`'s own `transform_stack` — this pass
    // derives it independently from the same deterministic primitive
    // stream the triangle lane's own (already transform-aware)
    // `EmbeddedRenderer::render_into` pass already consumed, same as
    // `clip_stack` just above.
    let mut transform_stack: Vec<crate::types::ActiveTransform> = Vec::new();
    let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
        label: Some("mikui-graphics Offscreen Capture Image Pass"),
        color_attachments: &[Some(wgpu::RenderPassColorAttachment {
            view,
            depth_slice: None,
            resolve_target: None,
            ops: wgpu::Operations {
                load: wgpu::LoadOp::Load,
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
            RenderCommand::Clip(_) => {
                for primitive in &scene.primitives[range] {
                    super::apply_clip_primitive(
                        primitive,
                        &mut clip_stack,
                        &mut clip_logical_stack,
                        device_pixel_ratio,
                        device_pixel_ratio_y,
                        target_width,
                        target_height,
                        transform_stack.last(),
                    );
                    apply_clip_mask_primitive(primitive, &mut mask_stack, transform_stack.last());
                }
            }
            RenderCommand::Transform(_) => {
                for primitive in &scene.primitives[range] {
                    super::apply_transform_primitive(primitive, &mut transform_stack);
                }
            }
            RenderCommand::Image(_) => {
                for primitive in &scene.primitives[range] {
                    let Primitive::Image(placed) = primitive else {
                        continue;
                    };
                    let Some(bind_group) = image_textures.resolve(device, queue, &placed.source)
                    else {
                        continue;
                    };
                    let Some((x, y, w, h)) = super::resolved_scissor(
                        clip_stack.last().copied(),
                        target_width,
                        target_height,
                    ) else {
                        continue;
                    };
                    let buffer = image_vertex_buffer(
                        device,
                        placed,
                        scene.viewport.width,
                        scene.viewport.height,
                        transform_stack.last(),
                    );
                    let mask = mask_stack.last().cloned().unwrap_or_else(empty_clip_mask);
                    let mask_bind_group = build_clip_mask_bind_group(
                        device,
                        &clip_mask_layout,
                        &mask,
                        device_pixel_ratio,
                        device_pixel_ratio_y,
                    );
                    pass.set_scissor_rect(x, y, w, h);
                    pass.set_pipeline(&pipeline);
                    pass.set_bind_group(0, bind_group, &[]);
                    pass.set_bind_group(1, &mask_bind_group, &[]);
                    pass.set_vertex_buffer(0, buffer.slice(..));
                    pass.draw(0..6, 0..1);
                }
            }
            _ => {}
        }
    }
}

/// Apply the sRGB OETF ([`linear_to_srgb`]) to the RGB channels of `rgba`'s
/// pixels in place; alpha is left untouched. The CPU-side counterpart to
/// the windowed path's present-pass encode, since [`capture_scene_rgba`]
/// has no present pass of its own.
///
/// **Un-premultiplies before encoding, but does not re-premultiply
/// afterward** — unlike `present.wgsl`'s `fs_present`. `rgba`'s own RGB is
/// premultiplied by this point (the offscreen target's clear is
/// premultiplied by `capture_scene_rgba_with_slug_weights`, same as
/// `Renderer::set_clear_color`), so encoding it directly would be the
/// exact #558 vibrancy review round 5 regression: an empty scene cleared
/// to 50%-transparent white read back as premultiplied `(128,128,128,
/// 128)`, encoded straight to `(188,188,188,128)` — visibly darkened —
/// instead of the correct `(255,255,255,128)`. Un-premultiplying first
/// (guarded against `a == 0`) recovers the real straight color before the
/// OETF runs. The result then stays straight, deliberately **not**
/// re-premultiplied the way `fs_present` is: a PNG's own standard
/// convention is straight alpha, not Core Animation's premultiplied-in-
/// gamma-space one — `fs_present`'s re-premultiply step is specific to
/// the real swapchain surface's own contract, which has no equivalent
/// here.
fn encode_srgb_in_place(rgba: &mut [u8]) {
    for pixel in rgba.chunks_exact_mut(4) {
        let a = pixel[3] as f32 / 255.0;
        for channel in &mut pixel[..3] {
            let premultiplied_linear = *channel as f32 / 255.0;
            let straight_linear = if a > 0.0 {
                premultiplied_linear / a
            } else {
                0.0
            };
            *channel = (linear_to_srgb(straight_linear) * 255.0)
                .round()
                .clamp(0.0, 255.0) as u8;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn encode_srgb_in_place_leaves_fixed_points_untouched_at_full_opacity() {
        // At `a == 1.0`, premultiplied and straight are identical, so this
        // must reproduce the pre-round-5 behavior exactly.
        let mut rgba = vec![0, 0, 0, 255, 255, 255, 255, 255];
        encode_srgb_in_place(&mut rgba);
        assert_eq!(&rgba[0..4], &[0, 0, 0, 255], "pure black is a fixed point");
        assert_eq!(
            &rgba[4..8],
            &[255, 255, 255, 255],
            "pure white is a fixed point; alpha is never touched"
        );
    }

    #[test]
    fn encode_srgb_in_place_brightens_a_mid_linear_value_at_full_opacity() {
        // 0.5 linear encodes to ~0.735 sRGB (~188/255) under the OETF —
        // noticeably brighter than the linear input, as a human viewing the
        // PNG directly (not through a linear-light compositor) expects.
        let mut rgba = vec![128, 128, 128, 255];
        encode_srgb_in_place(&mut rgba);
        assert!(
            rgba[0] > 180 && rgba[0] < 195,
            "mid-gray linear must encode brighter under the sRGB OETF, got {}",
            rgba[0]
        );
        assert_eq!(rgba[3], 255, "alpha is never touched by the encode");
    }

    #[test]
    fn encode_srgb_in_place_is_a_no_op_on_an_empty_buffer() {
        let mut rgba: Vec<u8> = Vec::new();
        encode_srgb_in_place(&mut rgba);
        assert!(rgba.is_empty());
    }

    // #558 vibrancy review round 5: `rgba`'s own RGB is premultiplied by
    // the time it reaches this function (the offscreen clear is
    // premultiplied, same as `Renderer::set_clear_color`), so these
    // exercise the un-premultiply step directly — the exact regression
    // the review found (an empty scene cleared to 50%-transparent white
    // darkening to `(188,188,188,128)` instead of staying
    // `(255,255,255,128)`).
    #[test]
    fn encode_srgb_in_place_unpremultiplies_before_encoding_a_translucent_white() {
        // Premultiplied linear white at 50% coverage: 255*0.502 ≈ 128 for
        // RGB, alpha 128 — exactly what a 50%-transparent white clear
        // produces for an empty scene.
        let mut rgba = vec![128, 128, 128, 128];
        encode_srgb_in_place(&mut rgba);
        assert_eq!(
            &rgba[..3],
            &[255, 255, 255],
            "must un-premultiply before encoding — white is a fixed point of the OETF, so a \
             correctly-recovered straight color must stay white, not darken to ~188"
        );
        assert_eq!(rgba[3], 128, "alpha is never touched");
    }

    #[test]
    fn encode_srgb_in_place_unpremultiplies_a_partial_coverage_color() {
        // Premultiplied linear mid-gray (straight 0.5) at 25% coverage:
        // premultiplied = 0.125 -> byte 32; alpha 0.25 -> byte 64.
        let mut rgba = vec![32, 32, 32, 64];
        encode_srgb_in_place(&mut rgba);
        for &c in &rgba[..3] {
            assert!(
                (182..=194).contains(&c),
                "un-premultiplying must recover straight mid-gray (0.5 linear), whose OETF is \
                 ~188 — got {c} (NOT re-premultiplied by alpha, unlike `fs_present`)"
            );
        }
        assert_eq!(rgba[3], 64, "alpha is never touched");
    }

    #[test]
    fn encode_srgb_in_place_handles_zero_alpha_without_divide_by_zero_garbage() {
        let mut rgba = vec![0, 0, 0, 0];
        encode_srgb_in_place(&mut rgba);
        assert_eq!(&rgba, &[0, 0, 0, 0]);
    }

    // ---- GPU acceptance test (requires a Vulkan + CPU adapter / Lavapipe) --
    //
    // Gated on `gpu-tests` specifically, same reasoning as
    // `offscreen::tests`'s own harness split — a consumer that depends on
    // this crate with only `offscreen` enabled must not pull a real-adapter
    // test into its own `cargo test --workspace`.
    #[cfg(feature = "gpu-tests")]
    mod gpu {
        use std::sync::Arc;

        use mikui_text::BitmapTextSystem;

        use super::super::*;
        use crate::types::{Color, CornerRadii, ImageEncoding, ImageSource, Point, Quad, Size};

        const W: u32 = 96;
        const H: u32 = 64;

        fn harness() -> OffscreenRenderer {
            let renderer = OffscreenRenderer::new(W, H).expect(
                "offscreen adapter/device must be available on the CI Vulkan/Lavapipe runner",
            );
            let info = renderer.adapter_info();
            eprintln!(
                "capture GPU test offscreen adapter: name={:?} backend={:?} device_type={:?}",
                info.name, info.backend, info.device_type
            );
            assert_eq!(info.backend, wgpu::Backend::Vulkan);
            assert_eq!(info.device_type, wgpu::DeviceType::Cpu);
            renderer
        }

        /// A tiny solid-blue PNG — mirrors `render::image_gpu`'s own
        /// `encode_solid_png` helper (not reused directly: that one is
        /// private to its own module), this crate's existing `png`
        /// dependency, no new one added for this test.
        fn encode_solid_blue_png() -> Vec<u8> {
            let pixels: Vec<u8> = [0u8, 0, 255, 255]
                .iter()
                .copied()
                .cycle()
                .take(16)
                .collect();
            let mut bytes = Vec::new();
            {
                let mut encoder = png::Encoder::new(&mut bytes, 2, 2);
                encoder.set_color(png::ColorType::Rgba);
                encoder.set_depth(png::BitDepth::Eight);
                let mut writer = encoder.write_header().expect("png header must write");
                writer
                    .write_image_data(&pixels)
                    .expect("png frame must write");
            }
            bytes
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

        /// `cargo test -p mikui-graphics --features gpu-tests --locked capture::tests::gpu`
        /// — a 96×64 scene with a pure-red `Quad` on the left third, a
        /// pure-blue decoded-bytes `Image` on the right third, and the
        /// background clear color showing through the middle third. Proves
        /// both of `capture_scene_rgba`'s passes (the `EmbeddedRenderer`
        /// triangle lane and this module's own `draw_images`) actually land
        /// pixels, and that the CPU-side sRGB encode is a no-op at the 0.0/
        /// 1.0 fixed points both lanes draw with here.
        #[test]
        fn capture_scene_rgba_draws_both_the_triangle_and_image_lanes() {
            let mut scene = Scene::new(Size::new(W as f32, H as f32));
            scene.quad(Quad {
                rect: Rect::new(Point::new(0.0, 0.0), Size::new(32.0, H as f32)),
                fill: Color::rgba(1.0, 0.0, 0.0, 1.0),
                corner_radii: CornerRadii::all(0.0),
                stroke: None,
            });
            scene.image(crate::types::PlacedImage {
                rect: Rect::new(Point::new(64.0, 0.0), Size::new(32.0, H as f32)),
                uv_min: [0.0, 0.0],
                uv_max: [1.0, 1.0],
                corner_radii: CornerRadii::all(0.0),
                source: ImageSource::Encoded {
                    encoding: ImageEncoding::Png,
                    bytes: Arc::from(encode_solid_blue_png().into_boxed_slice()),
                    cache_key: 1,
                },
            });

            let offscreen = harness();
            let text_system = BitmapTextSystem::new();
            let pixels = capture_scene_rgba(&offscreen, &scene, &text_system, None)
                .expect("capture must succeed");
            assert_eq!(pixels.len(), (W * H * 4) as usize);

            assert_eq!(
                texel(&pixels, 16, 32),
                [255, 0, 0, 255],
                "the Quad's authored pure red is a fixed point of the sRGB OETF, \
                 so the triangle lane's encode must round-trip it exactly"
            );
            assert_eq!(
                texel(&pixels, 80, 32),
                [0, 0, 255, 255],
                "the decoded PNG's authored pure blue is a fixed point too, \
                 proving `draw_images`'s second pass actually drew"
            );

            // The background strip (the middle third) was never drawn over,
            // so it still shows the sRGB-encoded clear color — the same
            // round-trip-through-an-8-bit-texture tolerance `offscreen`'s
            // own tests don't need (their clear colors are 0.0/1.0 fixed
            // points; `default_theme_surface()` is not). `None`'s own
            // fallback is `default_theme_surface()` (#549 follow-up review
            // — the library default theme's own `tokens.surface`, not this
            // crate's old, unrelated, fixed `native_clear_color` literal),
            // so the expected channel is computed from that live value
            // rather than a hand-picked literal that would go stale the
            // next time the catalog's own background token changes.
            let background = texel(&pixels, 48, 32);
            let expected = (crate::render::default_theme_surface().r * 255.0).round() as i32;
            assert!(
                (background[0] as i32 - expected).abs() <= 2,
                "background red channel {} must be close to the clear color's \
                 own encoded value {expected}",
                background[0]
            );
            assert_eq!(background[3], 255, "clear color is fully opaque");
        }

        /// #558 vibrancy review round 5 regression: an empty scene captured
        /// with a 50%-transparent white `clear_color` must read back as
        /// `(255, 255, 255, 128)` — straight white at half coverage — not
        /// the old bug's darkened `(188, 188, 188, 128)` (encoding the
        /// premultiplied `(128, 128, 128, 128)` clear directly instead of
        /// un-premultiplying first). `cargo test -p mikui-graphics --features
        /// gpu-tests --locked capture::tests::gpu`.
        #[test]
        fn capture_scene_rgba_with_slug_weights_does_not_darken_a_translucent_clear() {
            let scene = Scene::new(Size::new(W as f32, H as f32));
            let offscreen = harness();
            let text_system = BitmapTextSystem::new();
            let pixels = capture_scene_rgba_with_slug_weights(
                &offscreen,
                &scene,
                &text_system,
                None,
                None,
                None,
                Some(Color::rgba(1.0, 1.0, 1.0, 0.5)),
            )
            .expect("capture must succeed");

            // Tolerant ranges, not exact bytes: the GPU clear and the CPU
            // readback each quantize to u8 independently, so the
            // premultiplied RGB byte and the alpha byte can round by ±1
            // relative to each other even though the un-premultiply math
            // is exact. The old bug's darkened result (~188) is well
            // outside either range, so this still discriminates cleanly.
            let [r, g, b, a] = texel(&pixels, W / 2, H / 2);
            assert!(
                (250..=255).contains(&r) && (250..=255).contains(&g) && (250..=255).contains(&b),
                "a 50%-transparent white clear over an empty scene must stay close to straight \
                 white, not darken toward mid-gray (~188) — got [{r}, {g}, {b}, {a}]"
            );
            assert!(
                (126..=129).contains(&a),
                "alpha is never touched by the encode — got {a}"
            );
        }

        /// #511 regression: a `ScrollArea`'s content clip is a real
        /// rounded mask now (`Scene::push_clip_rounded`), not a plain
        /// rectangular scissor — a child quad filling the clip's own box
        /// must not paint past the rounded corner into the bounding
        /// rect's own square corner, even though a hard scissor would let
        /// it (this is the exact bug #511 reports). `cargo test -p
        /// mikui-graphics --features gpu-tests --locked capture::tests::gpu`.
        ///
        /// The clip is a 64×64 box (fits inside this module's 96×64
        /// canvas) with every corner radius 24 — radius chosen well
        /// short of half the box (32) so the two per-axis AA ramps on
        /// opposite edges of one corner's arc never overlap. The sample
        /// at (4, 4) sits 28.28px from the top-left arc's own center at
        /// (24, 24) — 4.28px outside the 24px radius, several pixels past
        /// the ~1px analytic AA ramp `ui_triangles.wgsl`'s
        /// `clip_mask_coverage` draws around the boundary — so it reads
        /// deterministically as excluded.
        #[test]
        fn capture_scene_rgba_clips_a_scroll_areas_content_to_its_rounded_corners() {
            let clip_rect = Rect::new(Point::new(0.0, 0.0), Size::new(H as f32, H as f32));
            let radius = 24.0;

            let mut scene = Scene::new(Size::new(W as f32, H as f32));
            scene.push_clip_rounded(clip_rect, CornerRadii::all(radius));
            scene.quad(Quad {
                rect: clip_rect,
                fill: Color::rgba(0.0, 0.0, 1.0, 1.0),
                corner_radii: CornerRadii::all(0.0),
                stroke: None,
            });
            scene.pop_clip();

            let offscreen = harness();
            let text_system = BitmapTextSystem::new();
            let pixels = capture_scene_rgba_with_slug_weights(
                &offscreen,
                &scene,
                &text_system,
                None,
                None,
                None,
                Some(Color::rgba(1.0, 0.0, 0.0, 1.0)),
            )
            .expect("capture must succeed");

            assert_eq!(
                texel(&pixels, 4, 4),
                [255, 0, 0, 255],
                "a pixel in the bounding box's own top-left corner, outside \
                 the rounded clip's quarter-circle, must still show the \
                 clear color through — a plain rectangular scissor (the \
                 #511 bug) would have let the child quad's fill paint over \
                 it instead"
            );
            assert_eq!(
                texel(&pixels, H / 2, H / 2),
                [0, 0, 255, 255],
                "a pixel well inside the rounded clip's own body must still \
                 show the child quad's fill"
            );
        }

        /// A tiny solid-green PNG — the `Image`-lane counterpart of
        /// `encode_solid_blue_png` above, used only by the regression
        /// below so its own fill color is visually distinct from the
        /// Quad test's blue.
        fn encode_solid_green_png() -> Vec<u8> {
            let pixels: Vec<u8> = [0u8, 255, 0, 255]
                .iter()
                .copied()
                .cycle()
                .take(16)
                .collect();
            let mut bytes = Vec::new();
            {
                let mut encoder = png::Encoder::new(&mut bytes, 2, 2);
                encoder.set_color(png::ColorType::Rgba);
                encoder.set_depth(png::BitDepth::Eight);
                let mut writer = encoder.write_header().expect("png header must write");
                writer
                    .write_image_data(&pixels)
                    .expect("png frame must write");
            }
            bytes
        }

        /// #511 regression, `Image`-lane counterpart to the `Quad` test
        /// above: `render::image`'s own clip-masked pipeline
        /// (`build_image_pipeline_clip_masked`, `fs_image_clip_masked`,
        /// bound at `@group(1)`) must exclude a pixel outside the
        /// rounded mask the same way the triangle lane's does — this is
        /// the one other primitive kind the issue names explicitly.
        ///
        /// The clip is a 64px-wide box spanning x:[32, 96] (clear of the
        /// `Quad` test's own x:[0, 64] clip, were the two ever combined
        /// in one scene) with every corner radius 24, same AA-clearance
        /// reasoning as the `Quad` test. The sample at (92, 4) sits
        /// 28.28px from the top-right arc's own center at (72, 24);
        /// (80, 32) sits 11.3px from it, well inside.
        #[test]
        fn capture_scene_rgba_clips_an_images_content_to_its_rounded_corners() {
            let clip_rect = Rect::new(Point::new(32.0, 0.0), Size::new(H as f32, H as f32));
            let radius = 24.0;

            let mut scene = Scene::new(Size::new(W as f32, H as f32));
            scene.push_clip_rounded(clip_rect, CornerRadii::all(radius));
            scene.image(crate::types::PlacedImage {
                rect: clip_rect,
                uv_min: [0.0, 0.0],
                uv_max: [1.0, 1.0],
                corner_radii: CornerRadii::all(0.0),
                source: ImageSource::Encoded {
                    encoding: ImageEncoding::Png,
                    bytes: Arc::from(encode_solid_green_png().into_boxed_slice()),
                    cache_key: 3,
                },
            });
            scene.pop_clip();

            let offscreen = harness();
            let text_system = BitmapTextSystem::new();
            let pixels = capture_scene_rgba_with_slug_weights(
                &offscreen,
                &scene,
                &text_system,
                None,
                None,
                None,
                Some(Color::rgba(1.0, 0.0, 0.0, 1.0)),
            )
            .expect("capture must succeed");

            assert_eq!(
                texel(&pixels, 92, 4),
                [255, 0, 0, 255],
                "a pixel in the bounding box's own top-right corner, outside \
                 the rounded clip's quarter-circle, must still show the \
                 clear color through — a plain rectangular scissor (the \
                 #511 bug) would have let the image's fill paint over it \
                 instead"
            );
            assert_eq!(
                texel(&pixels, 80, 32),
                [0, 255, 0, 255],
                "a pixel well inside the rounded clip's own body must still \
                 show the image's fill"
            );
        }

        /// #511 second review round, bug 1: a third nested rounded clip
        /// must not drop the outermost active constraint. Reproduced with
        /// two side-by-side regions, each its own independent clip nest,
        /// so one capture compares the "2 scopes active" control against
        /// the "3 scopes active" regression in one shot. Both regions
        /// share the same 100x100 rect/radius-30 outermost clip; only the
        /// *nesting depth* above the sampled corner differs between them
        /// — every scope past the first reuses the identical rect with
        /// radius 0 (no rounding of its own), isolating exactly one
        /// thing: whether the outermost radius-30 constraint stays
        /// enforced once more scopes nest inside it, not whether nested
        /// rounding composes correctly (that's #519's own, already-
        /// covered case).
        #[test]
        fn capture_scene_rgba_a_third_nested_rounded_clip_does_not_drop_the_outermost_constraint() {
            let offscreen = OffscreenRenderer::new(220, 110).expect(
                "offscreen adapter/device must be available on the CI Vulkan/Lavapipe runner",
            );
            let outer_radius = 30.0;
            let build_region = |scene: &mut Scene, origin_x: f32, depth: u32| {
                let rect = Rect::new(Point::new(origin_x, 0.0), Size::new(100.0, 100.0));
                scene.push_clip_rounded(rect, CornerRadii::all(outer_radius));
                for _ in 1..depth {
                    scene.push_clip_rounded(rect, CornerRadii::all(0.0));
                }
                scene.quad(Quad {
                    rect,
                    fill: Color::rgba(0.0, 0.0, 1.0, 1.0),
                    corner_radii: CornerRadii::all(0.0),
                    stroke: None,
                });
                for _ in 0..depth {
                    scene.pop_clip();
                }
            };

            let mut scene = Scene::new(Size::new(220.0, 110.0));
            build_region(&mut scene, 0.0, 2); // control: 2 scopes active
            build_region(&mut scene, 110.0, 3); // regression: 3 scopes active

            let text_system = BitmapTextSystem::new();
            let pixels = capture_scene_rgba_with_slug_weights(
                &offscreen,
                &scene,
                &text_system,
                None,
                None,
                None,
                Some(Color::rgba(1.0, 0.0, 0.0, 1.0)),
            )
            .expect("capture must succeed");
            let texel_220 = |x: u32, y: u32| -> [u8; 4] {
                let idx = ((y * 220 + x) * 4) as usize;
                [
                    pixels[idx],
                    pixels[idx + 1],
                    pixels[idx + 2],
                    pixels[idx + 3],
                ]
            };

            // (4, 4) sits 36.77px from each region's own top-left arc
            // center (30, 30) — outside the radius-30 boundary, so the
            // outermost clip's own corner must exclude it in BOTH
            // regions if ancestor constraints are never dropped.
            assert_eq!(
                texel_220(4, 4),
                [255, 0, 0, 255],
                "2 scopes active: the outermost radius-30 corner must \
                 exclude this point (sanity control)"
            );
            assert_eq!(
                texel_220(114, 4),
                [255, 0, 0, 255],
                "3 scopes active: the SAME outermost radius-30 constraint \
                 must still exclude this point — a capacity limit that \
                 silently drops the oldest (outermost) active clip, \
                 letting the two radius-0 inner scopes alone decide, \
                 would wrongly show the quad's fill here instead"
            );
            // Deep-interior sanity points — must show the quad's fill in
            // both regions, ruling out a degenerate all-background render
            // passing by luck.
            assert_eq!(texel_220(50, 50), [0, 0, 255, 255]);
            assert_eq!(texel_220(160, 50), [0, 0, 255, 255]);
        }

        /// #511 second review round, bug 2: a rounded clip's radius must
        /// not collapse to `dpr_x.min(dpr_y)` under anisotropic scaling.
        /// Physical canvas 128x64 over a 64x64 logical scene: dpr_x =
        /// 2.0, dpr_y = 1.0 — scaling a radius by the smaller of the two
        /// instead of each axis independently collapses what should be
        /// an elliptical physical corner into a smaller circular one,
        /// wrongly admitting a point just outside the true (elliptical)
        /// corner.
        #[test]
        fn capture_scene_rgba_rounded_clip_radius_does_not_collapse_under_anisotropic_dpr() {
            let offscreen = OffscreenRenderer::new(128, 64).expect(
                "offscreen adapter/device must be available on the CI Vulkan/Lavapipe runner",
            );

            let clip_rect = Rect::new(Point::new(0.0, 0.0), Size::new(64.0, 64.0));
            let radius = 24.0;
            let mut scene = Scene::new(Size::new(64.0, 64.0));
            scene.push_clip_rounded(clip_rect, CornerRadii::all(radius));
            scene.quad(Quad {
                rect: clip_rect,
                fill: Color::rgba(0.0, 0.0, 1.0, 1.0),
                corner_radii: CornerRadii::all(0.0),
                stroke: None,
            });
            scene.pop_clip();

            let text_system = BitmapTextSystem::new();
            let pixels = capture_scene_rgba_with_slug_weights(
                &offscreen,
                &scene,
                &text_system,
                None,
                None,
                None,
                Some(Color::rgba(1.0, 0.0, 0.0, 1.0)),
            )
            .expect("capture must succeed");
            let texel_128 = |x: u32, y: u32| -> [u8; 4] {
                let idx = ((y * 128 + x) * 4) as usize;
                [
                    pixels[idx],
                    pixels[idx + 1],
                    pixels[idx + 2],
                    pixels[idx + 3],
                ]
            };

            // Physical (16, 4): logical (8, 4) — 22.5px from the logical
            // corner's own (24, 24) center, well outside radius 24, so
            // the true elliptical physical corner (radius_x = 48,
            // radius_y = 24) must still exclude it: physical-space
            // distance test against an ellipse of semi-axes (48, 24)
            // centered at physical (48, 24) — point (16, 4) sits outside
            // that ellipse (((16-48)/48)^2 + ((4-24)/24)^2 = 0.444 +
            // 0.694 = 1.138 > 1).
            assert_eq!(
                texel_128(16, 4),
                [255, 0, 0, 255],
                "a point outside the true elliptical physical corner must \
                 show the clear color — collapsing the radius to \
                 dpr_x.min(dpr_y) instead of scaling each axis \
                 independently would wrongly shrink the corner's physical \
                 footprint and let this point read as inside instead"
            );
            // Deep-interior sanity point, physical (96, 32) i.e. logical
            // (48, 32): must always show the quad's fill.
            assert_eq!(texel_128(96, 32), [0, 0, 255, 255]);
        }

        /// #511 second review round, bug 2: `shadow.wgsl`'s `sd_round_box`
        /// doesn't clamp `radii` to the box's own half-size the way every
        /// other clip-mask SDF helper does — a `ClipMaskEntry` whose
        /// radius exceeds the clip rect's own half-dimensions (never
        /// clamped CPU-side the way `shadow_vertices` clamps a `Shadow`
        /// primitive's own `corner_radii` before upload) makes the SDF
        /// reject even the clip's dead center. A 10x10 clip (half-size
        /// 5,5) with radius 24 reproduces this: unclamped, `r=24` pushes
        /// `d = abs(p) - 5 + 24`, always positive, so even `p = (0,0)`
        /// (the clip's exact center) reads as outside.
        #[test]
        fn capture_scene_rgba_shadow_clip_mask_radius_does_not_reject_the_clips_own_center() {
            const CANVAS: u32 = 20;
            let offscreen = OffscreenRenderer::new(CANVAS, CANVAS).expect(
                "offscreen adapter/device must be available on the CI Vulkan/Lavapipe runner",
            );

            let clip_rect = Rect::new(Point::new(5.0, 5.0), Size::new(10.0, 10.0));
            let mut scene = Scene::new(Size::new(CANVAS as f32, CANVAS as f32));
            scene.push_clip_rounded(clip_rect, CornerRadii::all(24.0));
            // Covers the whole canvas (well past the clip rect on every
            // side), zero blur/spread, so the clip's own dead center sits
            // deep inside the shadow's silhouette — only `clip_mask_
            // coverage`'s own radius handling decides whether it shows.
            scene.shadow(crate::types::Shadow {
                rect: Rect::new(
                    Point::new(0.0, 0.0),
                    Size::new(CANVAS as f32, CANVAS as f32),
                ),
                blur_radius: 0.0,
                spread: 0.0,
                color: Color::rgba(0.0, 0.0, 1.0, 1.0),
                corner_radii: CornerRadii::all(0.0),
                offset_x: 0.0,
                offset_y: 0.0,
            });
            scene.pop_clip();

            let text_system = BitmapTextSystem::new();
            let pixels = capture_scene_rgba_with_slug_weights(
                &offscreen,
                &scene,
                &text_system,
                None,
                None,
                None,
                Some(Color::rgba(1.0, 0.0, 0.0, 1.0)),
            )
            .expect("capture must succeed");
            let texel_20 = |x: u32, y: u32| -> [u8; 4] {
                let idx = ((y * CANVAS + x) * 4) as usize;
                [
                    pixels[idx],
                    pixels[idx + 1],
                    pixels[idx + 2],
                    pixels[idx + 3],
                ]
            };

            // The clip's exact center (10, 10): an unclamped radius-24 SDF
            // rejects it outright (alpha stays 0, leaving the pure-red
            // clear color with zero blue); a correctly clamped radius
            // (min(5, 5) = 5) reads it as deep interior, letting the blue
            // shadow blend through.
            let center = texel_20(10, 10);
            assert!(
                center[2] > 64,
                "clip rect (10x10, radius 24) must not reject its own \
                 dead center — unclamped radii collapse the SDF to \
                 `always outside`, leaving the shadow's blue fully \
                 clipped away (got {center:?})"
            );
        }

        /// #504 sixth follow-up review (advisor-caught): `text_field_
        /// editable`'s selection recolor paints the label through a
        /// disjoint partition of clip-scoped passes (`crate::components::
        /// text_field`'s own doc) rather than one pass clipped to
        /// `text_rect`'s own edges — an earlier version of this fix
        /// bounded the "plain" passes to those edges instead, so a
        /// glyph's own ink overhanging past its advance cell (a real SFNT
        /// font's left sidebearing can be negative) landed in neither
        /// pass when the highlight started at the very first character.
        /// This renders the real production scene `text_field_editable`
        /// builds through the real `capture_scene_rgba` pipeline — the
        /// same `EmbeddedRenderer::render_into` dispatch loop and real
        /// `apply_clip_primitive`/`resolved_scissor` machinery
        /// `render/mod.rs`'s own windowed path uses — not a hand-rolled
        /// copy of the partition geometry, so a
        /// future change to either the partition or the scissor rounding
        /// is exercised here automatically.
        ///
        /// `#[cfg(feature = "slug")]`: unlike this module's other `gpu`
        /// tests, this one specifically exercises the real Slug GPU lane
        /// (`mikui-vector2d-wgpu`'s `SlugAdapter`, reached through
        /// `EmbeddedRenderer::render_into`) via a registered SFNT face —
        /// without this crate's own `slug` feature there is no Slug lane
        /// to route "j" through at all, so this would silently fall back
        /// to the built-in bitmap glyph instead of proving anything about
        /// the repro it names.
        #[cfg(feature = "slug")]
        #[test]
        fn text_field_editable_selection_preserves_a_glyphs_left_overhang_through_the_real_gpu_scissor(
        ) {
            use mikui_text::CompositeTextSystem;

            use crate::components::text_field_editable;
            use crate::text_edit::TextEditState;
            use crate::theme::InputStyle;
            use crate::types::{FontFaceId, FontWeight, Insets, TextAlign, TextStyle};

            // Lato (Google Fonts, SIL Open Font License 1.1) — test-only
            // fixture, never bundled into this crate's shipped (non-test)
            // code. The same font the original #504 report's "j" repro
            // used.
            const LATO: &[u8] =
                include_bytes!("../../../text/tests/fixtures/lato/Lato-Regular.ttf");

            let offscreen = harness();
            let mut text_system = CompositeTextSystem::new();
            let font_id = text_system
                .register_sfnt_face(Arc::from(LATO.to_vec().into_boxed_slice()), 0)
                .expect("Lato registers");

            // Pure red vs. pure green: distinct on disjoint channels, so a
            // selected-color leak or a lost-ink pixel both show up
            // unambiguously in the readback below.
            let text_color = Color::rgb(1.0, 0.0, 0.0);
            let selected_text_color = Color::rgb(0.0, 1.0, 0.0);
            let style = InputStyle {
                fill: Color::rgba(0.0, 0.0, 0.0, 0.0),
                stroke: Color::rgba(0.0, 0.0, 0.0, 0.0),
                text_color,
                text_style: TextStyle {
                    base_direction: Default::default(),
                    font: FontFaceId(font_id.raw()),
                    font_size_px: 32.0,
                    line_height_px: 36.0,
                    color: text_color,
                    align: TextAlign::Start,
                    weight: FontWeight::Regular,
                },
                corner_radius: 0.0,
                stroke_width: 0.0,
                padding: Insets::symmetric(4.0, 4.0),
                // Zero alpha: the highlight quad still emits (so its rect
                // is still there to read back below) but contributes no
                // visible blend of its own. A visible fill would AA-
                // feather a ring of partially-blue pixels just outside
                // the quad's own rect, which would fail the "nothing
                // outside the highlight changes" mask below for a reason
                // that has nothing to do with the selection-recoloring
                // bug this test actually guards against.
                selection_fill: Color::rgba(0.0, 0.0, 1.0, 0.0),
                selected_text_color,
                caret_color: Color::rgba(0.0, 0.0, 0.0, 0.0),
            };
            let rect = Rect::new(
                Point::new(4.0, 4.0),
                Size::new(W as f32 - 8.0, H as f32 - 8.0),
            );

            // Value "j": Lato's own left sidebearing for the hooked
            // descender is negative, so its ink overhangs past its own
            // advance-cell origin — exactly the shape of ink the old,
            // `text_rect`-bounded plain pass dropped when the highlight
            // started at the very first character.
            let value = "j";

            let unselected_state = TextEditState::new(value);
            let mut unselected_scene = Scene::new(Size::new(W as f32, H as f32));
            text_field_editable(
                &mut unselected_scene,
                rect,
                &unselected_state,
                style,
                &text_system,
                font_id,
                false,
            );
            let unselected =
                capture_scene_rgba(&offscreen, &unselected_scene, &text_system, Some(font_id))
                    .expect("capture must succeed");

            let mut selected_state = TextEditState::new(value);
            selected_state.move_home(false);
            selected_state.move_right(true);
            let mut selected_scene = Scene::new(Size::new(W as f32, H as f32));
            let text_rect = text_field_editable(
                &mut selected_scene,
                rect,
                &selected_state,
                style,
                &text_system,
                font_id,
                false,
            );
            let selected =
                capture_scene_rgba(&offscreen, &selected_scene, &text_system, Some(font_id))
                    .expect("capture must succeed");

            // The background never changes between the two renders, so any
            // pixel that differs from it is real ink.
            let background = texel(&unselected, 0, 0);
            let is_ink = |pixels: &[u8], x: u32, y: u32| texel(pixels, x, y) != background;

            // This repro depends on Lato's 'j' actually painting ink left
            // of `text_rect`'s own left edge in the unselected render —
            // confirmed once, offline, against this exact font/size via a
            // throwaway CPU-only check of `glyph_outline(gid).ink_bounds`
            // (min_x = -71 font units at units_per_em = 2000, i.e. ~1.1px
            // of overhang at this 32px size — comfortably above
            // float/AA slack) and of `place_slug_run`'s own output for
            // "j" (`bitmap_fallback` empty, one real `SlugGlyph`) — so
            // this is genuinely exercising the Slug lane, not a silent
            // bitmap-fallback.
            let text_x0 = text_rect.origin.x.round() as u32;
            let mut overhang_ink_pixels = 0;
            for y in 0..H {
                for x in 0..text_x0 {
                    if is_ink(&unselected, x, y) {
                        overhang_ink_pixels += 1;
                    }
                }
            }
            assert!(
                overhang_ink_pixels > 0,
                "this repro depends on Lato's 'j' actually painting ink \
                 left of text_rect's own left edge (x0={text_x0}) in the \
                 unselected render; if the fixture font changes and this \
                 stops holding, swap in a glyph that still overhangs"
            );

            // The invariant that actually encodes "selection recoloring
            // never escapes the real highlight": the only thing that may
            // differ between the unselected and selected captures is
            // pixels *inside* the highlight quad `text_field_editable`
            // itself emitted (whichever text color painted under it —
            // `selection_fill`'s own alpha is 0 above specifically so it
            // never itself contributes a difference). Every pixel outside
            // that quad — overhang included — must match (within 1 level
            // per channel, for any blend-order rounding), because outside
            // the highlight both renders paint the exact same glyph
            // geometry in the exact same plain `text_color`; a real
            // difference there is a dropped pixel (the overhang seam bug
            // this test is named for). The vertical-escape bug (a
            // selected-color leak above/below the highlight band within
            // its own column) can't be exercised here — this fixture's
            // `text_rect` is tall enough to contain all of 'j's ink inside
            // `[hy0, hy1)` — that one's covered on the CPU by
            // `text_field_editable_selected_color_never_escapes_the_highlights_own_y_range_even_in_a_short_box`
            // in `components::text_field`'s own tests.
            let highlight = selected_scene
                .primitives
                .iter()
                .find_map(|p| match p {
                    Primitive::Quad(q) if q.fill == style.selection_fill => Some(q.rect),
                    _ => None,
                })
                .expect("selection highlight quad present");
            let hx0 = highlight.origin.x.round() as u32;
            let hx1 = highlight.width_end().round() as u32;
            let hy0 = highlight.origin.y.round() as u32;
            let hy1 = highlight.height_end().round() as u32;

            const CHANNEL_TOLERANCE: i32 = 1;
            for y in 0..H {
                for x in 0..W {
                    if x >= hx0 && x < hx1 && y >= hy0 && y < hy1 {
                        continue;
                    }
                    let before = texel(&unselected, x, y);
                    let after = texel(&selected, x, y);
                    let matches = before
                        .iter()
                        .zip(after.iter())
                        .all(|(b, a)| (*b as i32 - *a as i32).abs() <= CHANNEL_TOLERANCE);
                    assert!(
                        matches,
                        "pixel ({x},{y}), outside the real highlight \
                         [{hx0}, {hx1}) x [{hy0}, {hy1}), changed once \
                         \"j\" was selected end to end: {before:?} -> \
                         {after:?} — either ink was dropped through a \
                         seam or the selected pass's green leaked past \
                         the real highlight"
                    );
                }
            }
        }

        /// #542: `capture_scene_rgba_with_slug_weights`'s own `clear_color`
        /// param must actually reach `offscreen.clear` — this is the one new
        /// capability `examples/wgpu-screenshot`'s `shadcn-parity-screenshot`
        /// binary depends on (clearing to a themed `WgpuTheme::tokens.surface`
        /// that may differ from the library *default* theme's own surface —
        /// `None`'s own fallback, see [`capture_scene_rgba_with_slug_weights`]'s
        /// own doc — so a themed capture's idle/disabled chrome composites
        /// against the same background it's actually drawn over, see that
        /// binary's own `page_background` doc comment). Pure white/black are
        /// fixed points
        /// of the sRGB OETF (same reasoning the test above's own red/blue
        /// quad comment gives), so a round-trip through the 8-bit offscreen
        /// texture can assert an exact match, not a tolerance band.
        #[test]
        fn capture_scene_rgba_with_slug_weights_honors_a_custom_clear_color() {
            let scene = Scene::new(Size::new(W as f32, H as f32));
            let offscreen = harness();
            let text_system = BitmapTextSystem::new();

            let white = capture_scene_rgba_with_slug_weights(
                &offscreen,
                &scene,
                &text_system,
                None,
                None,
                None,
                Some(Color::rgba(1.0, 1.0, 1.0, 1.0)),
            )
            .expect("capture must succeed");
            assert_eq!(
                texel(&white, W / 2, H / 2),
                [255, 255, 255, 255],
                "an explicit white clear_color must actually reach the offscreen clear, \
                 not silently fall back to this function's own None default"
            );

            let black = capture_scene_rgba_with_slug_weights(
                &offscreen,
                &scene,
                &text_system,
                None,
                None,
                None,
                Some(Color::rgba(0.0, 0.0, 0.0, 1.0)),
            )
            .expect("capture must succeed");
            assert_eq!(
                texel(&black, W / 2, H / 2),
                [0, 0, 0, 255],
                "a different clear_color on the same empty scene must paint a \
                 different background, proving the param is live, not ignored"
            );
        }
    }
}
