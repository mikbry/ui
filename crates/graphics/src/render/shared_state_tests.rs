//! Shared and per-window renderer state (ADR 0022, "Renderer split"). An
//! offscreen window is a `NativeFrame` that encodes into a texture. Runs on
//! Metal (macOS) or Vulkan (elsewhere).
//!
//! GPU objects are counted from the device's own counters. They count live
//! objects, so one that is built and dropped at once, or a rebuild that
//! replaces a cached object, does not show; comparing the cached handles
//! covers replacement. Identical bind group layouts are deduplicated by
//! wgpu, so their count cannot show a second one; the handles are compared.

use std::sync::Arc;

use super::offscreen::OffscreenRenderer;
use super::shared::ApplicationGpu;
use super::*;
#[cfg(feature = "slug")]
use crate::types::Primitive;
use crate::types::{
    Color, ImageEncoding, ImageSource, PlacedImage, Point, Quad, Shadow, Size, Text,
};

const SAMPLES: u32 = 4;
const SURFACE: wgpu::TextureFormat = wgpu::TextureFormat::Rgba8Unorm;
const OTHER_SURFACE: wgpu::TextureFormat = wgpu::TextureFormat::Bgra8Unorm;
const SMALL: (u32, u32) = (256, 192);
const LARGE: (u32, u32) = (320, 256);

fn host() -> OffscreenRenderer {
    let backend = if cfg!(target_os = "macos") {
        wgpu::Backends::METAL
    } else {
        wgpu::Backends::VULKAN
    };
    OffscreenRenderer::with_backends(backend, 1, 1)
        .expect("shared-state tests require an offscreen adapter")
}

fn application(host: &OffscreenRenderer) -> ApplicationGpu {
    ApplicationGpu::new(host.device().clone(), host.queue().clone())
}

#[cfg(feature = "slug")]
pub(super) struct Fonts {
    pub(super) system: mikui_text::CompositeTextSystem,
    pub(super) face: FontId,
}

#[cfg(not(feature = "slug"))]
pub(super) struct Fonts {
    pub(super) system: mikui_text::BitmapTextSystem,
}

#[cfg(feature = "slug")]
pub(super) fn fonts() -> Fonts {
    let mut system = mikui_text::CompositeTextSystem::new();
    let face = system
        .register_sfnt_face(
            Arc::from(
                include_bytes!("../../../text/tests/fixtures/abel/Abel-Regular.ttf").as_slice(),
            ),
            0,
        )
        .unwrap();
    Fonts { system, face }
}

#[cfg(not(feature = "slug"))]
pub(super) fn fonts() -> Fonts {
    Fonts {
        system: mikui_text::BitmapTextSystem::new(),
    }
}

/// An offscreen window.
pub(super) struct Window {
    pub(super) frame: NativeFrame,
    format: wgpu::TextureFormat,
    size: (u32, u32),
}

impl Window {
    /// Opaque windows draw into sRGB storage and transparent ones into linear
    /// storage, as the window renderer picks them on Metal.
    pub(super) fn new(
        application: &ApplicationGpu,
        format: wgpu::TextureFormat,
        transparent: bool,
        size: (u32, u32),
        fonts: &Fonts,
    ) -> Self {
        let intermediate = if transparent {
            INTERMEDIATE_FORMAT
        } else {
            OPAQUE_INTERMEDIATE_FORMAT
        };
        let mut frame = NativeFrame::with_shared(
            application,
            format,
            transparent,
            intermediate,
            SAMPLES,
            size,
        );
        frame.set_clear_color(if transparent {
            Color::rgba(0.2, 0.1, 0.3, 0.5)
        } else {
            Color::rgb(0.1, 0.1, 0.1)
        });
        #[cfg(feature = "slug")]
        {
            frame.slug_font_id = Some(fonts.face);
        }
        #[cfg(not(feature = "slug"))]
        let _ = fonts;
        Self {
            frame,
            format,
            size,
        }
    }

    /// Encode the scene, submit it and return the output's bytes.
    pub(super) fn draw(&mut self, fonts: &Fonts) -> Vec<u8> {
        let (commands, target) = self.encode(fonts);
        self.frame.queue.submit([commands]);
        read(&self.frame.device, &self.frame.queue, &target)
    }

    pub(super) fn encode(&mut self, fonts: &Fonts) -> (wgpu::CommandBuffer, wgpu::Texture) {
        let (width, height) = self.size;
        self.encode_scene(fonts, &scene(width, height), self.size)
    }

    /// Encode `scene` into a new target of `size`, the frame's own size.
    pub(super) fn encode_scene(
        &mut self,
        fonts: &Fonts,
        scene: &Scene,
        size: (u32, u32),
    ) -> (wgpu::CommandBuffer, wgpu::Texture) {
        let target = texture(
            &self.frame.device,
            self.format,
            size,
            wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
        );
        validate_layer_primitives(&scene.primitives).unwrap();
        let commands = self.frame.encode(
            scene,
            &fonts.system,
            &target.create_view(&Default::default()),
        );
        (commands, target)
    }
}

pub(super) fn texture(
    device: &wgpu::Device,
    format: wgpu::TextureFormat,
    (width, height): (u32, u32),
    usage: wgpu::TextureUsages,
) -> wgpu::Texture {
    device.create_texture(&wgpu::TextureDescriptor {
        label: Some("shared-state target"),
        size: wgpu::Extent3d {
            width,
            height,
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format,
        usage,
        view_formats: &[],
    })
}

pub(super) fn read(device: &wgpu::Device, queue: &wgpu::Queue, texture: &wgpu::Texture) -> Vec<u8> {
    let bytes_per_row = texture.width() * 4;
    assert_eq!(bytes_per_row % wgpu::COPY_BYTES_PER_ROW_ALIGNMENT, 0);
    let buffer = device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("shared-state readback"),
        size: u64::from(bytes_per_row) * u64::from(texture.height()),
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
                bytes_per_row: Some(bytes_per_row),
                rows_per_image: Some(texture.height()),
            },
        },
        texture.size(),
    );
    queue.submit([encoder.finish()]);
    buffer
        .slice(..)
        .map_async(wgpu::MapMode::Read, |result| result.unwrap());
    device.poll(wgpu::PollType::wait_indefinitely()).unwrap();
    let bytes = buffer.slice(..).get_mapped_range().unwrap().to_vec();
    buffer.unmap();
    bytes
}

pub(super) fn rect(x: f32, y: f32, width: f32, height: f32) -> Rect {
    Rect::new(Point::new(x, y), Size::new(width, height))
}

fn quad(bounds: Rect, fill: Color) -> Quad {
    Quad {
        rect: bounds,
        fill,
        corner_radii: CornerRadii::all(6.0),
        stroke: None,
    }
}

fn png_bytes() -> Arc<[u8]> {
    let mut bytes = Vec::new();
    let mut encoder = png::Encoder::new(&mut bytes, 2, 2);
    encoder.set_color(png::ColorType::Rgba);
    encoder.set_depth(png::BitDepth::Eight);
    let mut writer = encoder.write_header().unwrap();
    writer
        .write_image_data(&[
            255, 0, 0, 255, 0, 255, 0, 255, 0, 0, 255, 255, 255, 255, 0, 255,
        ])
        .unwrap();
    writer.finish().unwrap();
    bytes.into()
}

/// Every lane the window renderer has, at the same positions in every size.
pub(super) fn scene(width: u32, height: u32) -> Scene {
    let mut scene = Scene::new(Size::new(width as f32, height as f32));
    scene.shadow(Shadow {
        rect: rect(16.0, 16.0, 96.0, 64.0),
        blur_radius: 8.0,
        spread: 0.0,
        color: Color::rgba(0.0, 0.0, 0.0, 0.8),
        corner_radii: CornerRadii::all(8.0),
        offset_x: 0.0,
        offset_y: 4.0,
    });
    scene.quad(quad(
        rect(16.0, 16.0, 96.0, 64.0),
        Color::rgb(0.8, 0.3, 0.2),
    ));
    scene.image(PlacedImage {
        rect: rect(128.0, 16.0, 48.0, 48.0),
        uv_min: [0.0, 0.0],
        uv_max: [1.0, 1.0],
        corner_radii: CornerRadii::all(8.0),
        source: ImageSource::Encoded {
            encoding: ImageEncoding::Png,
            bytes: png_bytes(),
            cache_key: 7,
        },
    });
    scene.text(Text {
        rect: rect(24.0, 32.0, 88.0, 24.0),
        content: "Shared".into(),
        style: crate::WgpuTheme::dark().body_style(),
    });
    scene.backdrop(crate::types::Backdrop {
        rect: rect(64.0, 48.0, 96.0, 48.0),
        corner_radii: CornerRadii::all(10.0),
        blur_radius: 6.0,
        tint: Color::rgba(1.0, 1.0, 1.0, 0.2),
    });
    scene.push_layer(rect(184.0, 16.0, 56.0, 40.0));
    scene.quad(quad(
        rect(184.0, 16.0, 56.0, 40.0),
        Color::rgb(0.2, 0.7, 0.3),
    ));
    scene.pop_layer();
    scene.push_clip_rounded(rect(16.0, 104.0, 72.0, 40.0), CornerRadii::all(16.0));
    scene.quad(quad(
        rect(16.0, 104.0, 96.0, 64.0),
        Color::rgb(0.2, 0.4, 0.9),
    ));
    scene.pop_clip();
    #[cfg(feature = "slug")]
    vectors(&mut scene);
    scene
}

/// A filled path, which fills the geometry cache, and a dashed quadratic
/// stroke, which takes the lazily built analytic pipeline.
#[cfg(feature = "slug")]
fn vectors(scene: &mut Scene) {
    use mikui_vector::{DashPattern, LineCap, LineJoin, Stroke};
    use mikui_vector2d_wgpu::{Bounds, FillRule, PathCommand, Vec2, VectorPath};

    let path = |commands| {
        Arc::new(VectorPath::new(
            commands,
            FillRule::NonZero,
            Bounds::new(Vec2::ZERO, Vec2::ZERO),
        ))
    };
    scene.vector_path(crate::PlacedVectorPath {
        path: path(vec![
            PathCommand::MoveTo(Vec2::new(0.0, 0.0)),
            PathCommand::LineTo(Vec2::new(40.0, 0.0)),
            PathCommand::LineTo(Vec2::new(20.0, 32.0)),
            PathCommand::Close,
        ]),
        stroke: None,
        stroke_color: Color::rgb(1.0, 1.0, 1.0),
        fill_color: Some(Color::rgb(0.9, 0.8, 0.1)),
        origin_px: [104.0, 144.0],
        scale_px_per_unit: 1.0,
    });
    scene.vector_path(crate::PlacedVectorPath {
        path: path(vec![
            PathCommand::MoveTo(Vec2::new(0.0, 0.0)),
            PathCommand::QuadTo {
                control: Vec2::new(32.0, 40.0),
                to: Vec2::new(64.0, 0.0),
            },
        ]),
        stroke: Some(Stroke {
            width_px: 6.0,
            cap: LineCap::Round,
            join: LineJoin::Round,
            dash: Some(DashPattern {
                intervals: vec![10.0, 6.0],
                offset: 0.0,
            }),
        }),
        stroke_color: Color::rgb(1.0, 1.0, 1.0),
        fill_color: None,
        origin_px: [160.0, 144.0],
        scale_px_per_unit: 1.0,
    });
}

/// GPU pipeline-state objects alive on the device.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) struct Objects {
    render_pipelines: isize,
    shader_modules: isize,
    bind_group_layouts: isize,
    pipeline_layouts: isize,
    samplers: isize,
}

pub(super) fn objects(device: &wgpu::Device) -> Objects {
    device.poll(wgpu::PollType::wait_indefinitely()).unwrap();
    let hal = device.get_internal_counters().hal;
    Objects {
        render_pipelines: hal.render_pipelines.read(),
        shader_modules: hal.shader_modules.read(),
        bind_group_layouts: hal.bind_group_layouts.read(),
        pipeline_layouts: hal.pipeline_layouts.read(),
        samplers: hal.samplers.read(),
    }
}

/// What was decoded, encoded and uploaded so far.
#[derive(Debug, PartialEq)]
struct Content {
    image_bytes: u64,
    #[cfg(feature = "slug")]
    glyph_encodes: u64,
    #[cfg(feature = "slug")]
    glyph_blobs: usize,
    #[cfg(feature = "slug")]
    geometry: mikui_vector2d_wgpu::GeometryCacheStats,
}

fn content(window: &Window) -> Content {
    #[cfg(feature = "slug")]
    let blobs = window.frame.slug_text_cache.lock().unwrap();
    Content {
        image_bytes: window.frame.image_textures.uploaded_bytes(),
        #[cfg(feature = "slug")]
        glyph_encodes: blobs.misses(),
        #[cfg(feature = "slug")]
        glyph_blobs: blobs.len(),
        #[cfg(feature = "slug")]
        geometry: window.frame.slug_adapter.geometry_cache_stats(),
    }
}

fn assert_content_was_built(content: &Content) {
    assert!(content.image_bytes > 0);
    #[cfg(feature = "slug")]
    {
        assert!(content.glyph_encodes > 0);
        assert!(content.geometry.gpu_used_bytes > 0);
        assert!(content.geometry.cpu_path_entries > 0);
    }
}

fn assert_same_scene_handles(a: &Window, b: &Window) {
    assert_eq!(a.frame.ui_pipeline, b.frame.ui_pipeline);
    assert_eq!(a.frame.image_pipeline, b.frame.image_pipeline);
    assert_eq!(a.frame.shadow_pipeline, b.frame.shadow_pipeline);
    #[cfg(feature = "slug")]
    assert!(Arc::ptr_eq(&a.frame.slug_adapter, &b.frame.slug_adapter));
}

/// The quadratic stroke pipeline, built by the first window's first draw.
const LAZY_PIPELINES: isize = if cfg!(feature = "slug") { 1 } else { 0 };

#[test]
fn second_window_builds_no_pipeline_atlas_or_cache_again() {
    let host = host();
    let fonts = fonts();
    let application = application(&host);
    let mut a = Window::new(&application, SURFACE, false, SMALL, &fonts);
    let constructed = objects(host.device());
    assert!(constructed.render_pipelines > 0, "counters are not enabled");
    a.draw(&fonts);
    let built = objects(host.device());
    assert_eq!(
        built.render_pipelines,
        constructed.render_pipelines + LAZY_PIPELINES,
        "the first draw builds the lazy pipelines"
    );
    let cached = content(&a);
    assert_content_was_built(&cached);

    let mut b = Window::new(&application, SURFACE, false, LARGE, &fonts);
    assert_eq!(objects(host.device()), built, "opening the second window");
    b.draw(&fonts);
    assert_eq!(objects(host.device()), built, "its first draw");
    a.draw(&fonts);
    b.draw(&fonts);
    assert_eq!(objects(host.device()), built);
    assert_eq!(content(&b), cached);
    assert_same_scene_handles(&a, &b);
    assert_eq!(a.frame.present_pipeline, b.frame.present_pipeline);
    assert_eq!(
        a.frame.clip_mask_bind_group_layout,
        b.frame.clip_mask_bind_group_layout
    );
    assert_eq!(
        a.frame.present_bind_group_layout,
        b.frame.present_bind_group_layout
    );
    assert_eq!(a.frame.present_sampler, b.frame.present_sampler);
}

/// The request every window constructor makes, without a surface: the second
/// one gets the first one's device and caches, also once that window closed.
#[test]
fn application_requests_its_device_once() {
    let application = ApplicationRenderer::default();
    assert!(application.device().is_none());
    let open = || {
        let instance = application.instance(|| {
            let mut descriptor = wgpu::InstanceDescriptor::new_without_display_handle();
            descriptor.backends = if cfg!(target_os = "macos") {
                wgpu::Backends::METAL
            } else {
                wgpu::Backends::VULKAN
            };
            wgpu::Instance::new(descriptor)
        });
        let present = application.open(application.now(), instance, None);
        let present = present.unwrap().expect("a device");
        Window::new(&present.gpu, SURFACE, false, SMALL, &fonts())
    };
    let a = open();
    let device = a.frame.device.clone();
    assert_eq!(application.device(), Some(device.clone()));
    let built = objects(&device);
    assert!(built.render_pipelines > 0, "counters are not enabled");
    let b = open();
    assert_eq!(b.frame.device, device);
    assert_eq!(objects(&device), built);
    assert_same_scene_handles(&a, &b);
    drop((a, b));
    assert_eq!(open().frame.device, device);
    assert_eq!(objects(&device), built);
}

#[test]
fn new_surface_format_adds_only_its_present_pipeline() {
    let host = host();
    let fonts = fonts();
    let application = application(&host);
    let mut a = Window::new(&application, SURFACE, false, SMALL, &fonts);
    a.draw(&fonts);
    let before = objects(host.device());
    let cached = content(&a);

    let mut b = Window::new(&application, OTHER_SURFACE, false, LARGE, &fonts);
    b.draw(&fonts);
    let after = objects(host.device());
    assert_eq!(after.render_pipelines, before.render_pipelines + 1);
    assert_eq!(after.shader_modules, before.shader_modules);
    assert_eq!(after.pipeline_layouts, before.pipeline_layouts);
    assert_eq!(after.bind_group_layouts, before.bind_group_layouts);
    assert_eq!(after.samplers, before.samplers);
    assert_eq!(content(&b), cached);
    assert_same_scene_handles(&a, &b);
    assert_ne!(a.frame.present_pipeline, b.frame.present_pipeline);

    let mut c = Window::new(&application, OTHER_SURFACE, false, SMALL, &fonts);
    c.draw(&fonts);
    assert_eq!(objects(host.device()), after);
}

#[test]
fn new_intermediate_format_adds_one_set_of_scene_pipelines() {
    let host = host();
    let fonts = fonts();
    let empty = objects(host.device());
    let application = application(&host);
    let mut a = Window::new(&application, SURFACE, false, SMALL, &fonts);
    // Everything built so far is one scene set and one present pipeline.
    let scene_set = objects(host.device()).render_pipelines - empty.render_pipelines - 1;
    assert!(scene_set > 0, "counters are not enabled");
    a.draw(&fonts);
    let before = objects(host.device());
    let cached = content(&a);

    let mut b = Window::new(&application, SURFACE, true, LARGE, &fonts);
    b.draw(&fonts);
    let after = objects(host.device());
    assert_eq!(
        after.render_pipelines,
        before.render_pipelines + scene_set + LAZY_PIPELINES
    );
    assert_eq!(after.samplers, before.samplers);
    assert_eq!(content(&b), cached, "images, glyphs and geometry");
    assert_ne!(a.frame.ui_pipeline, b.frame.ui_pipeline);
    assert_eq!(a.frame.present_pipeline, b.frame.present_pipeline);

    let mut c = Window::new(&application, SURFACE, true, SMALL, &fonts);
    c.draw(&fonts);
    assert_eq!(objects(host.device()), after);
    assert_eq!(content(&c), cached);
    assert_same_scene_handles(&b, &c);
}

#[test]
fn second_window_leaves_both_windows_pixels_as_if_alone() {
    let host = host();
    let fonts = fonts();
    let shared = application(&host);
    let mut a = Window::new(&shared, SURFACE, false, SMALL, &fonts);
    let first = a.draw(&fonts);
    let mut b = Window::new(&shared, SURFACE, true, LARGE, &fonts);
    let second = b.draw(&fonts);
    assert!(first == a.draw(&fonts), "A changed once B existed");
    assert!(second == b.draw(&fonts), "B changed once A drew again");

    let alone = application(&host);
    let mut c = Window::new(&alone, SURFACE, true, LARGE, &fonts);
    assert!(second == c.draw(&fonts), "B differs from a window alone");
    let alone = application(&host);
    let mut d = Window::new(&alone, SURFACE, false, SMALL, &fonts);
    assert!(first == d.draw(&fonts), "A differs from a window alone");
}

/// Both windows are encoded before either is submitted, and they hint their
/// glyphs differently, so shared state must not carry one window's frame or
/// glyph outlines into the other.
#[test]
fn interleaved_windows_keep_their_own_frame_and_hinting() {
    let host = host();
    let fonts = fonts();
    let shared = application(&host);
    let open = |application: &ApplicationGpu, hinted: bool| {
        let size = if hinted { LARGE } else { SMALL };
        #[allow(unused_mut)]
        let mut window = Window::new(application, SURFACE, false, size, &fonts);
        #[cfg(feature = "slug")]
        if hinted {
            window.frame.slug_hinting = HintingMode::Full;
        }
        window
    };
    let mut a = open(&shared, false);
    let mut b = open(&shared, true);
    let (first, first_target) = a.encode(&fonts);
    let (second, second_target) = b.encode(&fonts);
    shared.queue.submit([first, second]);
    let first = read(&shared.device, &shared.queue, &first_target);
    let second = read(&shared.device, &shared.queue, &second_target);

    let alone = open(&application(&host), false).draw(&fonts);
    assert!(first == alone, "A differs from a window alone");
    let alone = open(&application(&host), true).draw(&fonts);
    assert!(second == alone, "B differs from a window alone");
    #[cfg(feature = "slug")]
    {
        let mut unhinted = open(&application(&host), true);
        unhinted.frame.slug_hinting = HintingMode::None;
        assert!(second != unhinted.draw(&fonts), "hinting changes nothing");
    }
}

#[test]
fn dropping_the_first_window_leaves_the_second_drawing() {
    let host = host();
    let fonts = fonts();
    let shared = application(&host);
    let mut a = Window::new(&shared, SURFACE, false, SMALL, &fonts);
    a.draw(&fonts);
    let mut b = Window::new(&shared, SURFACE, false, LARGE, &fonts);
    let before = b.draw(&fonts);
    drop(a);
    drop(shared);
    b.frame.resize(SMALL.0, SMALL.1);
    b.frame.resize(LARGE.0, LARGE.1);
    assert!(before == b.draw(&fonts));
    let alone = application(&host);
    let mut c = Window::new(&alone, SURFACE, false, LARGE, &fonts);
    assert!(before == c.draw(&fonts));
}

/// The window renderer has no reduced-resolution blur; the embedded path does.
/// Its pipelines are lazy, so two targets over the shared set are driven here.
#[test]
fn reduced_backdrop_pipelines_are_built_once() {
    let host = host();
    let application = application(&host);
    let device = &application.device;
    let format = OPAQUE_INTERMEDIATE_FORMAT;
    let pipelines = application.scene_pipelines(format, 1);
    let before = objects(device);
    let panel = crate::types::Backdrop {
        rect: rect(32.0, 32.0, 160.0, 96.0),
        corner_radii: CornerRadii::all(8.0),
        blur_radius: 96.0,
        tint: Color::rgba(1.0, 1.0, 1.0, 0.2),
    };

    let composite = |(width, height): (u32, u32)| {
        let mut blur = BackdropBlur::from_pipelines(&pipelines.backdrop, width, height);
        blur.host_half_resolution = true;
        let usage = wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING;
        let source =
            texture(device, format, (width, height), usage).create_view(&Default::default());
        let target =
            texture(device, format, (width, height), usage).create_view(&Default::default());
        let mut encoder = device.create_command_encoder(&Default::default());
        assert!(blur.try_composite_reduced(
            &mut Default::default(),
            device,
            &mut encoder,
            BackdropCompositeTarget {
                source: &source,
                draw_target: &target,
                resolve_target: None,
            },
            &panel,
            1.0,
            (0, 0, width, height),
            &application.clip_mask_bind_group_layout,
            &application.noop_clip_mask_bind_group,
        ));
        application.queue.submit([encoder.finish()]);
        blur
    };

    let _a = composite(SMALL);
    let first = objects(device);
    assert_eq!(first.render_pipelines, before.render_pipelines + 4);
    let _b = composite(LARGE);
    assert_eq!(objects(device), first);
}

/// A text system that fails if the glyph cache is locked while it runs.
#[cfg(feature = "slug")]
struct Unlocked {
    system: mikui_text::CompositeTextSystem,
    cache: Arc<std::sync::Mutex<SlugBlobCache>>,
    /// Without a face, glyphs are extracted through `glyph_outline`.
    hide_face: bool,
    calls: std::sync::atomic::AtomicUsize,
    outline_calls: std::sync::atomic::AtomicUsize,
}

#[cfg(feature = "slug")]
impl Unlocked {
    fn check(&self) {
        assert!(self.cache.try_lock().is_ok(), "glyph cache is locked");
        self.calls
            .fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    }
}

#[cfg(feature = "slug")]
impl TextSystem for Unlocked {
    fn resolve_font(&self, query: &mikui_text::FontQuery) -> Option<FontId> {
        self.check();
        self.system.resolve_font(query)
    }

    fn register_font_bytes(
        &self,
        bytes: Arc<[u8]>,
        index: u32,
    ) -> Result<FontId, mikui_text::TextError> {
        self.system.register_font_bytes(bytes, index)
    }

    fn layout(
        &self,
        text: &str,
        spec: &mikui_text::LayoutSpec,
        max_width_px: Option<f32>,
    ) -> Vec<mikui_text::LayoutRun> {
        self.check();
        self.system.layout(text, spec, max_width_px)
    }

    fn rasterize(
        &self,
        key: mikui_text::GlyphCacheKey,
    ) -> Result<mikui_text::GlyphImage, mikui_text::TextError> {
        self.check();
        self.system.rasterize(key)
    }

    fn glyph_outline(
        &self,
        key: &mikui_text::OutlineKey,
    ) -> Result<mikui_text::GlyphOutline, mikui_text::TextError> {
        self.check();
        self.outline_calls
            .fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        self.system.glyph_outline(key)
    }

    fn sfnt_face(&self, font_id: FontId) -> Option<&mikui_text::SfntFace> {
        self.check();
        (!self.hide_face)
            .then(|| self.system.sfnt_face(font_id))
            .flatten()
    }

    fn families(&self) -> Vec<String> {
        self.system.families()
    }
}

#[cfg(feature = "slug")]
#[test]
fn glyph_cache_is_unlocked_while_the_text_system_runs() {
    let host = host();
    let application = application(&host);
    for hide_face in [false, true] {
        let Fonts { system, face } = fonts();
        let text = Unlocked {
            system,
            cache: application.slug_blobs.clone(),
            hide_face,
            calls: Default::default(),
            outline_calls: Default::default(),
        };
        let encoded_before = application.slug_blobs.lock().unwrap().misses();
        let mut frame = NativeFrame::with_shared(
            &application,
            SURFACE,
            false,
            OPAQUE_INTERMEDIATE_FORMAT,
            SAMPLES,
            SMALL,
        );
        frame.slug_font_id = Some(face);
        let target = texture(
            host.device(),
            SURFACE,
            SMALL,
            wgpu::TextureUsages::RENDER_ATTACHMENT,
        );
        let mut scene = scene(SMALL.0, SMALL.1);
        scene
            .primitives
            .retain(|primitive| matches!(primitive, Primitive::Text(_)));
        let commands = frame.encode(&scene, &text, &target.create_view(&Default::default()));
        application.queue.submit([commands]);
        assert!(text.calls.load(std::sync::atomic::Ordering::Relaxed) > 0);
        assert!(application.slug_blobs.lock().unwrap().misses() > encoded_before);
        let outlines = text
            .outline_calls
            .load(std::sync::atomic::Ordering::Relaxed);
        assert_eq!(outlines > 0, hide_face, "the glyph extraction path");
    }
}
