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
use super::image::{build_image_pipeline, image_vertex_buffer, ImageTextures};
use super::offscreen::{OffscreenError, OffscreenRenderer};
use super::scissor_rect_px;
use crate::render_command::{build_render_commands, classify_primitive, RenderCommand};
use crate::types::linear_to_srgb;
use crate::{Primitive, Rect, Scene};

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
/// Clears to the same dark app background the windowed path clears to
/// ([`super::clear_color`]) before either lane draws, so a capture's
/// background matches what a real window shows underneath any themed
/// content.
pub fn capture_scene_rgba(
    offscreen: &OffscreenRenderer,
    scene: &Scene,
    text_system: &dyn TextSystem,
    slug_font_id: Option<mikui_text::FontId>,
) -> Result<Vec<u8>, OffscreenError> {
    let (width, height) = offscreen.size();
    offscreen.clear(super::clear_color());

    let device = offscreen.device();
    let queue = offscreen.queue();
    let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
        label: Some("mikui-wgpu Offscreen Capture Encoder"),
    });

    let mut embedded =
        EmbeddedRenderer::new(device, offscreen.format(), EmbeddedColorSpace::Linear);
    #[cfg(feature = "slug")]
    embedded.set_slug_font(slug_font_id);
    #[cfg(not(feature = "slug"))]
    let _ = slug_font_id;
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
    let pipeline = build_image_pipeline(device, format, 1, image_textures.bind_group_layout());
    let device_pixel_ratio = target_width as f32 / scene.viewport.width.max(1.0);
    // `scissor_rect_px`'s own y-axis ratio (#374 review follow-up round 3)
    // — see that function's doc comment for why reusing `device_pixel_ratio`
    // (width-derived) for the y-axis drifts from where content actually
    // lands once `target_width`/`target_height` carry independent rounding.
    let device_pixel_ratio_y = target_height as f32 / scene.viewport.height.max(1.0);

    // Recompute the clip stack from the same `Clip` commands the triangle
    // lane's own pass already consumed — the two passes derive it
    // independently from the same deterministic primitive stream, so there
    // is nothing to share between them.
    let commands = build_render_commands(&scene.primitives, classify_primitive);
    let mut clip_stack: Vec<Rect> = Vec::new();
    let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
        label: Some("mikui-wgpu Offscreen Capture Image Pass"),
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
                    match primitive {
                        Primitive::PushClip(rect) => {
                            let narrowed = match clip_stack.last() {
                                Some(parent) => parent.intersect(*rect),
                                None => *rect,
                            };
                            clip_stack.push(narrowed);
                        }
                        Primitive::PopClip => {
                            clip_stack.pop();
                        }
                        _ => unreachable!(
                            "classify_primitive routes only PushClip/PopClip to RenderLane::Clip"
                        ),
                    }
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
                    let Some((x, y, w, h)) = scissor_rect_px(
                        clip_stack.last().copied(),
                        device_pixel_ratio,
                        device_pixel_ratio_y,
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
                    );
                    pass.set_scissor_rect(x, y, w, h);
                    pass.set_pipeline(&pipeline);
                    pass.set_bind_group(0, bind_group, &[]);
                    pass.set_vertex_buffer(0, buffer.slice(..));
                    pass.draw(0..6, 0..1);
                }
            }
            _ => {}
        }
    }
}

/// Apply the sRGB OETF ([`linear_to_srgb`]) to the RGB channels of `rgba`'s
/// pixels in place; alpha is left untouched (straight, not gamma-encoded —
/// the same convention `present.wgsl`'s `fs_present` follows). The CPU-side
/// counterpart to the windowed path's present-pass encode, since
/// [`capture_scene_rgba`] has no present pass of its own.
fn encode_srgb_in_place(rgba: &mut [u8]) {
    for pixel in rgba.chunks_exact_mut(4) {
        for channel in &mut pixel[..3] {
            let linear = *channel as f32 / 255.0;
            *channel = (linear_to_srgb(linear) * 255.0).round().clamp(0.0, 255.0) as u8;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn encode_srgb_in_place_leaves_fixed_points_untouched() {
        let mut rgba = vec![0, 0, 0, 255, 255, 255, 255, 128];
        encode_srgb_in_place(&mut rgba);
        assert_eq!(&rgba[0..4], &[0, 0, 0, 255], "pure black is a fixed point");
        assert_eq!(
            &rgba[4..8],
            &[255, 255, 255, 128],
            "pure white is a fixed point; alpha is never touched"
        );
    }

    #[test]
    fn encode_srgb_in_place_brightens_a_mid_linear_value() {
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

        /// `cargo test -p mikui-wgpu --features gpu-tests --locked capture::tests::gpu`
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
            // points; `clear_color()` is not).
            let background = texel(&pixels, 48, 32);
            let expected = (0.09_f32 * 255.0).round() as i32;
            assert!(
                (background[0] as i32 - expected).abs() <= 2,
                "background red channel {} must be close to the clear color's \
                 own encoded value {expected}",
                background[0]
            );
            assert_eq!(background[3], 255, "clear color is fully opaque");
        }
    }
}
