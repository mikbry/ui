//! `Primitive::Scrim` pixels against a Gaussian computed here, on the CPU, on
//! sRGB-encoded values. Runs on Metal (macOS) or Vulkan (elsewhere).
//!
//! The targets are the two a browser canvas gives: `Rgba8UnormSrgb` blended in
//! linear light, and `Rgba8Unorm` holding encoded values. The page is written
//! straight into the target, so no rasteriser edge enters the comparison.

use mikui_color::{linear_to_srgb, srgb_to_linear};
use mikui_style::element::Scrim as Recipe;
use mikui_text::BitmapTextSystem;

use super::offscreen::OffscreenRenderer;
use super::*;
use crate::components::BlendSpace;
use crate::scene::{Primitive, Quad, Scrim, Text};
use crate::types::{Color, CornerRadii, Point, Size, TextStyle};
use crate::{EmbeddedColorSpace, EmbeddedRenderer, Scene, WgpuTheme};

const W: u32 = 128;
const H: u32 = 96;
/// Levels of 255 a channel may differ from the CPU result.
const TOLERANCE: i32 = 2;

/// Premultiplied sRGB-encoded pixels, the space CSS filters and composites in.
#[derive(Clone)]
struct Image {
    width: u32,
    height: u32,
    pixels: Vec<[f64; 4]>,
}

impl Image {
    fn new(width: u32, height: u32, at: impl Fn(u32, u32) -> [f64; 4]) -> Self {
        let pixels = (0..height)
            .flat_map(|y| (0..width).map(move |x| (x, y)))
            .map(|(x, y)| at(x, y))
            .collect();
        Self {
            width,
            height,
            pixels,
        }
    }

    fn opaque(width: u32, height: u32, at: impl Fn(u32, u32) -> u8) -> Self {
        Self::new(width, height, |x, y| {
            let v = f64::from(at(x, y)) / 255.0;
            [v, v, v, 1.0]
        })
    }

    /// One axis of the full convolution, clamped to the image.
    fn convolve(&self, sigma: f64, vertical: bool) -> Self {
        let reach = (6.0 * sigma).ceil() as i64;
        let weights: Vec<f64> = (-reach..=reach)
            .map(|i| (-(i * i) as f64 / (2.0 * sigma * sigma)).exp())
            .collect();
        let total: f64 = weights.iter().sum();
        Self::new(self.width, self.height, |x, y| {
            let mut sum = [0.0; 4];
            for (i, weight) in (-reach..=reach).zip(&weights) {
                let (mut x, mut y) = (i64::from(x), i64::from(y));
                if vertical {
                    y = (y + i).clamp(0, i64::from(self.height) - 1);
                } else {
                    x = (x + i).clamp(0, i64::from(self.width) - 1);
                }
                let pixel = self.pixels[(y as u32 * self.width + x as u32) as usize];
                for (sum, value) in sum.iter_mut().zip(pixel) {
                    *sum += value * weight / total;
                }
            }
            sum
        })
    }

    /// CSS `backdrop-filter: blur(sigma)` under a black of `alpha`.
    fn scrimmed(&self, sigma: f64, alpha: f64) -> Self {
        let mut out = self.convolve(sigma, false).convolve(sigma, true);
        for pixel in &mut out.pixels {
            for channel in &mut pixel[..3] {
                *channel *= 1.0 - alpha;
            }
            pixel[3] = alpha + pixel[3] * (1.0 - alpha);
        }
        out
    }
}

#[derive(Clone, Copy, Debug)]
enum Target {
    Srgb,
    Encoded,
}

const TARGETS: [Target; 2] = [Target::Srgb, Target::Encoded];

impl Target {
    fn format(self) -> wgpu::TextureFormat {
        match self {
            Target::Srgb => wgpu::TextureFormat::Rgba8UnormSrgb,
            Target::Encoded => wgpu::TextureFormat::Rgba8Unorm,
        }
    }

    fn color_space(self) -> EmbeddedColorSpace {
        match self {
            Target::Srgb => EmbeddedColorSpace::Linear,
            Target::Encoded => EmbeddedColorSpace::EncodedUnorm,
        }
    }

    fn blend_space(self) -> BlendSpace {
        self.color_space().into()
    }

    /// The bytes the target stores for `image`.
    fn store(self, image: &Image) -> Vec<u8> {
        let byte = |v: f64| (v * 255.0).round().clamp(0.0, 255.0) as u8;
        image
            .pixels
            .iter()
            .flat_map(|&[r, g, b, a]| {
                let channel = |v: f64| match self {
                    Target::Encoded => v,
                    Target::Srgb if a == 0.0 => 0.0,
                    Target::Srgb => {
                        f64::from(linear_to_srgb(srgb_to_linear((v / a) as f32) * a as f32))
                    }
                };
                [
                    byte(channel(r)),
                    byte(channel(g)),
                    byte(channel(b)),
                    byte(a),
                ]
            })
            .collect()
    }
}

struct Gpu {
    offscreen: OffscreenRenderer,
    /// One for all draws: a renderer replays cached geometry only for the
    /// same text system.
    text: BitmapTextSystem,
}

impl Gpu {
    fn new() -> Self {
        let backend = if cfg!(target_os = "macos") {
            wgpu::Backends::METAL
        } else {
            wgpu::Backends::VULKAN
        };
        Self {
            text: BitmapTextSystem::new(),
            offscreen: OffscreenRenderer::with_backends(backend, 1, 1)
                .expect("scrim tests require an offscreen adapter"),
        }
    }

    fn texture(&self, format: wgpu::TextureFormat, size: (u32, u32)) -> wgpu::Texture {
        self.offscreen
            .device()
            .create_texture(&wgpu::TextureDescriptor {
                label: Some("scrim test target"),
                size: wgpu::Extent3d {
                    width: size.0,
                    height: size.1,
                    depth_or_array_layers: 1,
                },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format,
                usage: wgpu::TextureUsages::RENDER_ATTACHMENT
                    | wgpu::TextureUsages::TEXTURE_BINDING
                    | wgpu::TextureUsages::COPY_SRC
                    | wgpu::TextureUsages::COPY_DST,
                view_formats: &[],
            })
    }

    fn write(&self, texture: &wgpu::Texture, bytes: &[u8]) {
        self.offscreen.queue().write_texture(
            texture.as_image_copy(),
            bytes,
            wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(texture.width() * 4),
                rows_per_image: None,
            },
            texture.size(),
        );
    }

    fn read(&self, texture: &wgpu::Texture) -> Vec<u8> {
        let device = self.offscreen.device();
        let row = texture.width() * 4;
        let padded = row.next_multiple_of(wgpu::COPY_BYTES_PER_ROW_ALIGNMENT);
        let buffer = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("scrim test readback"),
            size: u64::from(padded * texture.height()),
            usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
            mapped_at_creation: false,
        });
        let mut encoder = device.create_command_encoder(&Default::default());
        encoder.copy_texture_to_buffer(
            texture.as_image_copy(),
            wgpu::TexelCopyBufferInfo {
                buffer: &buffer,
                layout: wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(padded),
                    rows_per_image: None,
                },
            },
            texture.size(),
        );
        self.offscreen.queue().submit([encoder.finish()]);
        buffer
            .slice(..)
            .map_async(wgpu::MapMode::Read, |result| result.unwrap());
        device.poll(wgpu::PollType::wait_indefinitely()).unwrap();
        let mapped = buffer.slice(..).get_mapped_range().unwrap();
        mapped
            .chunks(padded as usize)
            .flat_map(|line| line[..row as usize].iter().copied())
            .collect()
    }

    fn renderer(&self, target: Target) -> EmbeddedRenderer {
        EmbeddedRenderer::new(
            self.offscreen.device(),
            target.format(),
            target.color_space(),
        )
    }

    /// Draw `scene` over the readable `texture`.
    fn draw(&self, renderer: &mut EmbeddedRenderer, texture: &wgpu::Texture, scene: &Scene) {
        let mut encoder = self
            .offscreen
            .device()
            .create_command_encoder(&Default::default());
        renderer.render_into_readable(
            self.offscreen.device(),
            self.offscreen.queue(),
            &mut encoder,
            &texture.create_view(&Default::default()),
            (texture.width(), texture.height()),
            scene,
            &self.text,
        );
        self.offscreen.queue().submit([encoder.finish()]);
    }

    /// Draw `scene` over `page` and return the target's bytes.
    fn render(&self, target: Target, page: &Image, scene: &Scene) -> Vec<u8> {
        let texture = self.texture(target.format(), (page.width, page.height));
        self.write(&texture, &target.store(page));
        self.draw(&mut self.renderer(target), &texture, scene);
        self.read(&texture)
    }
}

#[track_caller]
fn assert_close(actual: &[u8], expected: &[u8], width: u32, label: &str) {
    assert_eq!(actual.len(), expected.len(), "{label}: size");
    let (index, difference) = actual
        .iter()
        .zip(expected)
        .map(|(&a, &e)| (i32::from(a) - i32::from(e)).abs())
        .enumerate()
        .max_by_key(|&(_, difference)| difference)
        .unwrap();
    let pixel = index / 4;
    assert!(
        difference <= TOLERANCE,
        "{label}: ({}, {}) channel {} is {}, expected {}",
        pixel as u32 % width,
        pixel as u32 / width,
        index % 4,
        actual[index],
        expected[index],
    );
}

fn full(size: (u32, u32), density: f32) -> Rect {
    Rect::new(
        Point::new(0.0, 0.0),
        Size::new(size.0 as f32 / density, size.1 as f32 / density),
    )
}

fn scrim(rect: Rect, recipe: Recipe, page: u8, space: BlendSpace) -> Primitive {
    let color = Color::rgba(0.0, 0.0, 0.0, recipe.alpha);
    let grey = f32::from(page) / 255.0;
    Primitive::Scrim(Scrim {
        rect,
        color,
        sigma: recipe.blur,
        fallback: crate::theme::css_neutral_fill(color, Color::from_srgb(grey, grey, grey), space),
    })
}

/// A scene of a `size` target at `density` holding `primitives`.
fn scene(size: (u32, u32), density: f32, primitives: impl IntoIterator<Item = Primitive>) -> Scene {
    let mut scene = Scene::new(full(size, density).size);
    for primitive in primitives {
        scene.push(primitive);
    }
    scene
}

fn modal(size: (u32, u32), target: Target) -> Primitive {
    scrim(full(size, 1.0), Recipe::MODAL, 255, target.blend_space())
}

fn dark_page() -> u8 {
    (WgpuTheme::dark().tokens.surface.r * 255.0).round() as u8
}

fn pages() -> Vec<(&'static str, Image)> {
    let dark = dark_page();
    vec![
        (
            "step across",
            Image::opaque(W, H, |x, _| if x < W / 2 { 0 } else { 255 }),
        ),
        (
            "step down",
            Image::opaque(W, H, |_, y| if y < H / 2 { 0 } else { 255 }),
        ),
        (
            "1 px columns",
            Image::opaque(W, H, |x, _| if x % 2 == 0 { 0 } else { 255 }),
        ),
        (
            "1 px rows",
            Image::opaque(W, H, |_, y| if y % 2 == 0 { 0 } else { 255 }),
        ),
        ("light flat", Image::opaque(W, H, |_, _| 255)),
        ("dark flat", Image::opaque(W, H, move |_, _| dark)),
        (
            "bright patch on dark",
            Image::opaque(W, H, move |x, y| {
                if (40..72).contains(&x) && (30..54).contains(&y) {
                    250
                } else {
                    dark
                }
            }),
        ),
    ]
}

#[test]
fn scrim_is_a_gaussian_on_srgb_values_with_the_css_dim() {
    let gpu = Gpu::new();
    for (name, page) in pages() {
        for recipe in [Recipe::MODAL, Recipe::FLOATING_PANEL] {
            for density in [1.0, 2.0] {
                let expected =
                    page.scrimmed(f64::from(recipe.blur * density), f64::from(recipe.alpha));
                for target in TARGETS {
                    let primitive = scrim(full((W, H), density), recipe, 255, target.blend_space());
                    let actual = gpu.render(target, &page, &scene((W, H), density, [primitive]));
                    assert_close(
                        &actual,
                        &target.store(&expected),
                        W,
                        &format!("{name}, {recipe:?}, {density}x, {target:?}"),
                    );
                }
            }
        }
    }
}

#[test]
fn scrim_keeps_the_alpha_of_a_transparent_target() {
    let gpu = Gpu::new();
    // Half-transparent grey beside nothing at all.
    let page = Image::new(W, H, |x, _| {
        let a = 128.0 / 255.0;
        if x < W / 2 {
            [0.8 * a, 0.8 * a, 0.8 * a, a]
        } else {
            [0.0; 4]
        }
    });
    let expected = page.scrimmed(4.0, f64::from(Recipe::MODAL.alpha));
    for target in TARGETS {
        let actual = gpu.render(target, &page, &scene((W, H), 1.0, [modal((W, H), target)]));
        assert_close(&actual, &target.store(&expected), W, &format!("{target:?}"));
    }
}

#[test]
fn a_panel_after_the_scrim_is_sharp_and_unchanged() {
    let gpu = Gpu::new();
    let panel = Primitive::Quad(Quad {
        rect: Rect::new(Point::new(32.0, 24.0), Size::new(64.0, 48.0)),
        fill: Color::from_srgb(0.9, 0.5, 0.2),
        corner_radii: CornerRadii::all(0.0),
        stroke: None,
    });
    let (_, page) = pages().swap_remove(2);
    for target in TARGETS {
        let plain = gpu.render(target, &page, &scene((W, H), 1.0, [panel.clone()]));
        let behind = gpu.render(
            target,
            &page,
            &scene((W, H), 1.0, [modal((W, H), target), panel.clone()]),
        );
        for y in 26..70 {
            let row = (y * W + 34) as usize * 4..(y * W + 94) as usize * 4;
            assert_eq!(behind[row.clone()], plain[row], "{target:?}, row {y}");
        }
    }
}

#[test]
fn a_scene_without_a_scrim_is_unchanged_and_allocates_nothing() {
    let gpu = Gpu::new();
    let (_, page) = pages().swap_remove(6);
    let quad = Primitive::Quad(Quad {
        rect: Rect::new(Point::new(10.0, 10.0), Size::new(30.0, 20.0)),
        fill: Color::rgba(1.0, 0.0, 0.0, 0.5),
        corner_radii: CornerRadii::all(6.0),
        stroke: None,
    });
    for target in TARGETS {
        let scene = scene((W, H), 1.0, [quad.clone()]);
        let texture = gpu.texture(target.format(), (W, H));
        gpu.write(&texture, &target.store(&page));
        let mut renderer = gpu.renderer(target);
        gpu.draw(&mut renderer, &texture, &scene);
        assert_eq!(renderer.scrim_scratch_size(), None);

        let plain = gpu.texture(target.format(), (W, H));
        gpu.write(&plain, &target.store(&page));
        let mut encoder = gpu
            .offscreen
            .device()
            .create_command_encoder(&Default::default());
        gpu.renderer(target).render_into(
            gpu.offscreen.device(),
            gpu.offscreen.queue(),
            &mut encoder,
            &plain.create_view(&Default::default()),
            (W, H),
            &scene,
            &BitmapTextSystem::new(),
        );
        gpu.offscreen.queue().submit([encoder.finish()]);
        assert_eq!(gpu.read(&texture), gpu.read(&plain), "{target:?}");
    }
}

/// Straight sRGB-encoded rgb and alpha of one stored pixel.
fn straight(target: Target, stored: &[u8]) -> [f64; 4] {
    let alpha = f64::from(stored[3]) / 255.0;
    let channel = |byte: u8| {
        let value = f64::from(byte) / 255.0;
        if alpha == 0.0 {
            return 0.0;
        }
        match target {
            Target::Encoded => value / alpha,
            Target::Srgb => f64::from(linear_to_srgb(srgb_to_linear(value as f32) / alpha as f32)),
        }
    };
    [
        channel(stored[0]),
        channel(stored[1]),
        channel(stored[2]),
        alpha,
    ]
}

#[test]
fn a_scrim_left_to_the_host_lowers_alpha_and_paints_no_colour() {
    let gpu = Gpu::new();
    for (name, page) in pages() {
        for recipe in [Recipe::MODAL, Recipe::FLOATING_PANEL] {
            // Not black, so that a colour painted by mistake shows.
            let color = Color::rgba(0.2, 0.4, 0.6, recipe.alpha);
            let primitive = Primitive::Scrim(Scrim {
                rect: full((W, H), 1.0),
                color,
                sigma: recipe.blur,
                fallback: color,
            });
            let scene = scene((W, H), 1.0, [primitive]);
            // The blurred page, and its share of the mix as alpha.
            let share = 1.0 - f64::from(recipe.alpha);
            let mut expected = page
                .convolve(f64::from(recipe.blur), false)
                .convolve(f64::from(recipe.blur), true);
            for pixel in &mut expected.pixels {
                *pixel = pixel.map(|value| value * share);
            }
            for target in TARGETS {
                let label = format!("{name}, {recipe:?}, {target:?}");
                let texture = gpu.texture(target.format(), (W, H));
                gpu.write(&texture, &target.store(&page));
                let mut renderer = gpu.renderer(target);
                renderer.set_scrims_in_alpha(true);
                gpu.draw(&mut renderer, &texture, &scene);
                let actual = gpu.read(&texture);
                assert_close(&actual, &target.store(&expected), W, &label);

                // Laid over the scrim's colour it is what painting gives.
                let painted = gpu.render(target, &page, &scene);
                for (shown, painted) in actual.chunks(4).zip(painted.chunks(4)) {
                    let shown = straight(target, shown);
                    let painted = straight(target, painted);
                    for (c, under) in [color.r, color.g, color.b].into_iter().enumerate() {
                        let mixed = shown[c] * shown[3] + f64::from(under) * (1.0 - shown[3]);
                        // Both are 8-bit results: compare them as levels.
                        let (mixed, painted) =
                            ((mixed * 255.0).round(), (painted[c] * 255.0).round());
                        assert!(
                            (mixed - painted).abs() <= 1.0,
                            "{label}: {mixed} over the colour, {painted} painted"
                        );
                    }
                }
            }
        }
    }
}

#[test]
fn a_panel_after_a_scrim_left_to_the_host_is_opaque_and_nested_scrims_multiply() {
    let gpu = Gpu::new();
    let panel = Primitive::Quad(Quad {
        rect: Rect::new(Point::new(32.0, 24.0), Size::new(64.0, 48.0)),
        fill: Color::from_srgb(0.9, 0.5, 0.2),
        corner_radii: CornerRadii::all(0.0),
        stroke: None,
    });
    let (_, page) = pages().swap_remove(4);
    for target in TARGETS {
        let draw = |primitives: &[Primitive]| {
            let texture = gpu.texture(target.format(), (W, H));
            gpu.write(&texture, &target.store(&page));
            let mut renderer = gpu.renderer(target);
            renderer.set_scrims_in_alpha(true);
            gpu.draw(
                &mut renderer,
                &texture,
                &scene((W, H), 1.0, primitives.iter().cloned()),
            );
            gpu.read(&texture)
        };
        let one = modal((W, H), target);
        let behind = draw(&[one.clone(), panel.clone()]);
        let plain = gpu.render(target, &page, &scene((W, H), 1.0, [panel.clone()]));
        let middle = ((48 * W + 64) * 4) as usize;
        assert_eq!(behind[middle..middle + 4], plain[middle..middle + 4]);
        assert_eq!(behind[middle + 3], 255, "{target:?}");

        let nested = draw(&[one.clone(), one]);
        let share = (1.0 - f64::from(Recipe::MODAL.alpha)).powi(2);
        let alpha = i32::from(nested[3]);
        assert!(
            (alpha - (share * 255.0).round() as i32).abs() <= 1,
            "{target:?}: nested alpha {alpha}"
        );
    }
}

#[test]
fn nested_scrims_apply_one_over_the_other() {
    let gpu = Gpu::new();
    let (_, page) = pages().swap_remove(0);
    let once = page.scrimmed(4.0, f64::from(Recipe::MODAL.alpha));
    let twice = once.scrimmed(8.0, f64::from(Recipe::FLOATING_PANEL.alpha));
    for target in TARGETS {
        let outer = modal((W, H), target);
        let inner = scrim(
            full((W, H), 1.0),
            Recipe::FLOATING_PANEL,
            255,
            target.blend_space(),
        );
        let actual = gpu.render(target, &page, &scene((W, H), 1.0, [outer, inner]));
        assert_close(&actual, &target.store(&twice), W, &format!("{target:?}"));
    }
}

#[test]
fn scrim_follows_a_resized_target() {
    let gpu = Gpu::new();
    for target in TARGETS {
        let mut renderer = gpu.renderer(target);
        for size in [(W, H), (200, 120), (96, 64)] {
            let page = Image::opaque(size.0, size.1, |x, _| if x < size.0 / 2 { 0 } else { 255 });
            let texture = gpu.texture(target.format(), size);
            gpu.write(&texture, &target.store(&page));
            gpu.draw(
                &mut renderer,
                &texture,
                &scene(size, 1.0, [modal(size, target)]),
            );
            assert_eq!(renderer.scrim_scratch_size(), Some(size));
            let expected = page.scrimmed(4.0, f64::from(Recipe::MODAL.alpha));
            assert_close(
                &gpu.read(&texture),
                &target.store(&expected),
                size.0,
                &format!("{size:?}, {target:?}"),
            );
        }
    }
}

/// A disabled group before and after a scrim: the same pixels as drawing the
/// three one after the other, on the target the layer compositor serves here.
#[test]
fn disabled_layers_and_scrims_keep_scene_order() {
    let gpu = Gpu::new();
    let target = Target::Encoded;
    let (_, page) = pages().swap_remove(2);
    let layer = |x: f32| {
        let rect = Rect::new(Point::new(x, 20.0), Size::new(40.0, 40.0));
        vec![
            Primitive::PushLayer(crate::scene::DisabledLayerMarker { rect, opacity: 0.5 }),
            Primitive::Quad(Quad {
                rect,
                fill: Color::from_srgb(1.0, 0.0, 0.0),
                corner_radii: CornerRadii::all(0.0),
                stroke: None,
            }),
            Primitive::PopLayer,
        ]
    };
    let parts = [
        layer(20.0),
        vec![modal((W, H), target)],
        layer(70.0),
        vec![modal((W, H), target)],
    ];
    let separate = gpu.texture(target.format(), (W, H));
    gpu.write(&separate, &target.store(&page));
    let mut renderer = gpu.renderer(target);
    for part in parts.clone() {
        gpu.draw(&mut renderer, &separate, &scene((W, H), 1.0, part));
    }
    let together = gpu.render(target, &page, &scene((W, H), 1.0, parts.concat()));
    assert_close(&together, &gpu.read(&separate), W, "scene order");
}

/// The same scene through one renderer, readable and then not: the scrim ends
/// a triangle run in one and is part of it in the other, so neither may replay
/// the other's cached runs.
#[test]
fn cached_triangle_runs_are_not_shared_between_the_two_paths() {
    let gpu = Gpu::new();
    let target = Target::Srgb;
    let (_, page) = pages().swap_remove(4);
    let text = Primitive::Text(Text {
        rect: Rect::new(Point::new(8.0, 8.0), Size::new(100.0, 20.0)),
        content: "under".into(),
        style: TextStyle {
            base_direction: Default::default(),
            font: crate::types::FontFaceId(0),
            font_size_px: 14.0,
            line_height_px: 18.0,
            color: Color::rgb(0.0, 0.0, 0.0),
            align: crate::types::TextAlign::Start,
            weight: crate::types::FontWeight::Regular,
        },
    });
    let scene = scene((W, H), 1.0, [text, modal((W, H), target)]);
    let texture = gpu.texture(target.format(), (W, H));
    let mut renderer = gpu.renderer(target);
    let flat = |renderer: &mut EmbeddedRenderer| {
        gpu.write(&texture, &target.store(&page));
        let mut encoder = gpu
            .offscreen
            .device()
            .create_command_encoder(&Default::default());
        renderer.render_into(
            gpu.offscreen.device(),
            gpu.offscreen.queue(),
            &mut encoder,
            &texture.create_view(&Default::default()),
            (W, H),
            &scene,
            &gpu.text,
        );
        gpu.offscreen.queue().submit([encoder.finish()]);
        gpu.read(&texture)
    };
    let fresh = gpu.render(target, &page, &scene);
    let fresh_flat = flat(&mut gpu.renderer(target));
    assert_ne!(fresh, fresh_flat, "the fallback does not blur");
    for _ in 0..2 {
        gpu.write(&texture, &target.store(&page));
        gpu.draw(&mut renderer, &texture, &scene);
        assert_eq!(gpu.read(&texture), fresh);
        assert_eq!(flat(&mut renderer), fresh_flat);
    }
}

/// Where the live target cannot be sampled the page is dimmed and left sharp,
/// whatever else the call was given.
#[test]
fn embedded_entry_points_paint_the_fallback_dim() {
    let gpu = Gpu::new();
    let text = BitmapTextSystem::new();
    let (device, queue) = (gpu.offscreen.device(), gpu.offscreen.queue());
    for level in [255, dark_page(), 250] {
        let page = Image::opaque(W, H, |x, _| if x < W / 2 { level } else { level / 2 });
        for target in TARGETS {
            let expected = Image::opaque(W, H, |x, _| {
                let under = if x < W / 2 { level } else { level / 2 };
                (f32::from(under) * (1.0 - Recipe::MODAL.alpha)).round() as u8
            });
            let fallback = scrim(
                full((W, H), 1.0),
                Recipe::MODAL,
                level,
                target.blend_space(),
            );
            let scene = scene((W, H), 1.0, [fallback]);
            // The linear alpha is solved against one page colour, so only that
            // half is exact there.
            let width = match target {
                Target::Srgb => W / 2,
                Target::Encoded => W,
            };
            let left = |bytes: Vec<u8>| {
                bytes
                    .chunks((W * 4) as usize)
                    .flat_map(|row| row[..(width * 4) as usize].to_vec())
                    .collect::<Vec<_>>()
            };
            let check = |label: &str, texture: &wgpu::Texture| {
                assert_close(
                    &left(gpu.read(texture)),
                    &left(target.store(&expected)),
                    width,
                    &format!("{label}, page {level}, {target:?}"),
                );
            };
            let drawn = |draw: &dyn Fn(&mut wgpu::CommandEncoder, &wgpu::Texture)| {
                let texture = gpu.texture(target.format(), (W, H));
                gpu.write(&texture, &target.store(&page));
                let mut encoder = device.create_command_encoder(&Default::default());
                draw(&mut encoder, &texture);
                queue.submit([encoder.finish()]);
                texture
            };

            check(
                "render_into",
                &drawn(&|encoder, texture| {
                    gpu.renderer(target).render_into(
                        device,
                        queue,
                        encoder,
                        &texture.create_view(&Default::default()),
                        (W, H),
                        &scene,
                        &text,
                    );
                }),
            );
            if matches!(target, Target::Srgb) {
                check(
                    "render_into_with_layers",
                    &drawn(&|encoder, texture| {
                        gpu.renderer(target)
                            .render_into_with_layers(device, queue, encoder, texture, &scene, &text)
                            .expect("a scrim is not a backdrop");
                    }),
                );
                // The caller's snapshot holds no UI: it must not be sampled.
                let snapshot = gpu.texture(target.format(), (W, H));
                check(
                    "render_into_with_backdrop",
                    &drawn(&|encoder, texture| {
                        gpu.renderer(target)
                            .render_into_with_backdrop(
                                device,
                                queue,
                                encoder,
                                crate::EmbeddedBackdropTarget {
                                    source: &snapshot,
                                    destination: texture,
                                },
                                &scene,
                                &text,
                            )
                            .expect("a caller's snapshot");
                    }),
                );
            }
        }
    }
}

/// An open Alert Dialog, walked and drawn: the page shows black at 10% over
/// its own colour, in both themes, on both targets and both paths.
#[test]
fn open_alert_dialog_dims_the_page_to_the_css_colour() {
    use mikui_core::components::alert_dialog::{self, AlertDialogSize};
    use mikui_core::components::{AlertDialog, Mikui as CoreMikui};

    let gpu = Gpu::new();
    let size = (400, 400);
    let mut core = CoreMikui::new().child(AlertDialog::new("Delete").size(AlertDialogSize::Sm));
    let ids: Vec<_> = core.tree().nodes().map(|node| node.id).collect();
    let trigger = ids
        .into_iter()
        .find(|&id| alert_dialog::open_alert_dialog(core.tree_mut(), id))
        .expect("a trigger");
    assert_eq!(alert_dialog::open_trigger_ids(core.tree()), [trigger]);
    let text_system = BitmapTextSystem::new();
    for theme in [WgpuTheme::light(), WgpuTheme::dark()] {
        let level = (theme.tokens.surface.r * 255.0).round() as u8;
        let dimmed = (theme.tokens.surface.r * 255.0 * (1.0 - Recipe::MODAL.alpha)).round() as i32;
        for target in TARGETS {
            let options = crate::walker::WalkOptions {
                viewport: full(size, 1.0).size,
                theme,
                text_system: &text_system,
                slug_font_id: None,
                slug_font_id_bold: None,
                slug_font_id_medium: None,
                caret_visible: true,
                focus_ring_fade_delta: 1.0,
                scroll_offsets: &Default::default(),
                hovered_node: None,
                armed_node: None,
                focused_node: None,
                root_backdrop: Some(theme.tokens.surface),
                blend_space: target.blend_space(),
            };
            let walked = crate::walker::walk_app_tree(
                core.tree(),
                &crate::bridge::WgpuRendererRegistry::with_defaults(),
                &options,
            )
            .unwrap();
            let page = Image::opaque(size.0, size.1, |_, _| level);
            let readable = gpu.render(target, &page, &walked.scene);
            let texture = gpu.texture(target.format(), size);
            gpu.write(&texture, &target.store(&page));
            let mut encoder = gpu
                .offscreen
                .device()
                .create_command_encoder(&Default::default());
            gpu.renderer(target).render_into(
                gpu.offscreen.device(),
                gpu.offscreen.queue(),
                &mut encoder,
                &texture.create_view(&Default::default()),
                size,
                &walked.scene,
                &text_system,
            );
            gpu.offscreen.queue().submit([encoder.finish()]);
            for (path, bytes) in [("readable", readable), ("fallback", gpu.read(&texture))] {
                // The far corner: clear of the trigger and of the panel.
                let corner = i32::from(bytes[(size.0 * (size.1 - 8) - 8) as usize * 4]);
                assert!(
                    (corner - dimmed).abs() <= TOLERANCE,
                    "{path}, page {level}, {target:?}: {corner}, expected {dimmed}"
                );
            }
        }
    }
}

/// The windowed renderer, with and without MSAA, against the same frame drawn
/// without the scrim. Its intermediate stores 8-bit linear values, so the
/// page here is light enough for that storage.
#[test]
fn windowed_frame_dims_and_blurs_what_is_under_the_scrim() {
    let gpu = Gpu::new();
    let format = wgpu::TextureFormat::Rgba8Unorm;
    let text = BitmapTextSystem::new();
    let block = Primitive::Quad(Quad {
        rect: Rect::new(Point::new(0.0, 0.0), Size::new(64.0, 96.0)),
        fill: Color::from_srgb(0.6, 0.6, 0.6),
        corner_radii: CornerRadii::all(0.0),
        stroke: None,
    });
    let page = Primitive::Quad(Quad {
        rect: full((W, H), 1.0),
        fill: Color::from_srgb(1.0, 1.0, 1.0),
        corner_radii: CornerRadii::all(0.0),
        stroke: None,
    });
    for samples in [1, 4] {
        let mut window = NativeFrame::new(
            gpu.offscreen.device().clone(),
            gpu.offscreen.queue().clone(),
            format,
            false,
            format,
            samples,
            (W, H),
        );
        let frame = |window: &mut NativeFrame, scene: &Scene| {
            let texture = gpu.texture(format, (W, H));
            let commands = window.encode(scene, &text, &texture.create_view(&Default::default()));
            gpu.offscreen.queue().submit([commands]);
            gpu.read(&texture)
        };
        let plain = frame(
            &mut window,
            &scene((W, H), 1.0, [page.clone(), block.clone()]),
        );
        assert!(window.scrim.is_none(), "no scrim, nothing allocated");
        let dimmed = frame(
            &mut window,
            &scene(
                (W, H),
                1.0,
                [page.clone(), block.clone(), modal((W, H), Target::Srgb)],
            ),
        );
        let under = Image::new(W, H, |x, y| {
            let at = ((y * W + x) * 4) as usize;
            [0, 1, 2, 3].map(|c| f64::from(plain[at + c]) / 255.0)
        });
        let expected = under.scrimmed(4.0, f64::from(Recipe::MODAL.alpha));
        assert_close(
            &dimmed,
            &Target::Encoded.store(&expected),
            W,
            &format!("{samples} samples"),
        );
        // A scrim first in the frame still finds the cleared target.
        frame(
            &mut window,
            &scene((W, H), 1.0, [modal((W, H), Target::Srgb)]),
        );
    }
}
