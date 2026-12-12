//! Host-owned targets + one retained AppTree through resize/DPI/UI-scale.
//! Run with --features resolution-probe --example retained-resolution.
//! Optional first argument: output directory for verified PNG frames.
//! No window, surface, input simulation, private renderer API or GPU-test harness.

use mikui_core::components::Mikui;
use mikui_runtime::{AppTree, TextVariant};
use mikui_wgpu::{
    Color, EmbeddedColorSpace, EmbeddedRenderer, Point, Primitive, Rect, Size, WgpuApp,
    WgpuRendererRegistry, WgpuTheme,
};
use std::path::Path;
#[cfg(feature = "slug")]
use std::sync::Arc;

const FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Rgba8UnormSrgb;

fn main() {
    let output = std::env::args_os().nth(1);
    pollster::block_on(run(output.as_deref().map(Path::new)));
}

fn retained_ui() -> WgpuApp {
    let mut tree = AppTree::new();
    let root = tree.root();
    let page = tree.push_view(root, "flex flex-col p-4 gap-4").unwrap();
    let heading = tree.push_view(page, "h-8").unwrap();
    tree.push_text(heading, "HOST", TextVariant::Body, "text-sm")
        .unwrap();
    let row = tree
        .push_view(page, "flex flex-col md:flex-row justify-between gap-4")
        .unwrap();
    for (fill, label) in [("bg-card", "MENU"), ("bg-accent", "READY")] {
        let panel = tree
            .push_view(row, format!("w-64 h-16 p-4 {fill}"))
            .unwrap();
        tree.push_text(panel, label, TextVariant::Body, "text-sm")
            .unwrap();
    }
    assert!(tree.nodes().all(|node| node.resolved.unknown_count == 0));
    let mut app = WgpuApp::with_app_tree(
        Mikui::with_tree(tree),
        WgpuRendererRegistry::with_defaults(),
    );
    let mut theme = WgpuTheme::light();
    theme.tokens.card_fill = Color::rgb(1.0, 0.0, 0.0);
    theme.tokens.button_ghost_active_fill = Color::rgb(0.0, 1.0, 0.0);
    theme.tokens.body_foreground = Color::rgb(1.0, 1.0, 1.0);
    app.set_theme(theme);
    #[cfg(feature = "slug")]
    {
        let mut text = mikui_text::CompositeTextSystem::new();
        let font = text
            .register_sfnt_face(
                Arc::from(
                    include_bytes!("../../../crates/text/tests/fixtures/lato/Lato-Regular.ttf")
                        .as_slice(),
                ),
                0,
            )
            .expect("embedded host font");
        app.set_text_system(Arc::new(text));
        app.set_slug_font_id(Some(font));
    }
    app
}

async fn run(output: Option<&Path>) {
    let instance =
        wgpu::Instance::new(wgpu::InstanceDescriptor::new_without_display_handle_from_env());
    let adapter = instance
        .request_adapter(&wgpu::RequestAdapterOptions::default())
        .await
        .expect("host adapter required; no silent skip");
    let info = adapter.get_info();
    println!(
        "retained_resolution adapter={:?} backend={:?} device_type={:?} slug={}",
        info.name,
        info.backend,
        info.device_type,
        cfg!(feature = "slug")
    );
    let (device, queue) = adapter
        .request_device(&wgpu::DeviceDescriptor::default())
        .await
        .expect("host device required");
    let mut renderer = EmbeddedRenderer::new(&device, FORMAT, EmbeddedColorSpace::Linear);
    let mut app = retained_ui();
    #[cfg(feature = "slug")]
    renderer.set_slug_font(app.slug_font_id());
    if let Some(output) = output {
        std::fs::create_dir_all(output).unwrap();
    }

    // Same tree and renderer throughout. Sizes are PHYSICAL pixels, not
    // logical viewport sizes multiplied by DPI. Include both directions,
    // a scale-only report, minimized reports, and a return to the first size.
    let mut cases = Vec::new();
    for size in [(1280, 720), (1280, 800), (3440, 1440)] {
        for dpi in [1.0, 2.0, 3.0] {
            cases.push((size, dpi, 1.0));
        }
    }
    cases.extend([
        ((1280, 800), 1.0, 1.0),
        ((1280, 800), 1.0, 1.5),
        ((1280, 800), 1.0, 2.0),
        ((1280, 800), 1.0, 1.0),
        ((1280, 800), 2.0, 1.5),
        ((1280, 800), 2.0, 1.0),
        ((1280, 720), 1.0, 1.0),
    ]);
    let case_count = cases.len();
    let mut previous_surface = None;
    let mut first_pixels = None;
    for (index, ((width, height), dpi, ui_scale)) in cases.into_iter().enumerate() {
        if previous_surface != Some((width, height, dpi)) {
            app.set_surface_size(width, height, dpi);
            previous_surface = Some((width, height, dpi));
        }
        // An unchanged surface changes ONLY user scale, with no resize report.
        app.set_ui_scale(ui_scale);
        assert!(
            app.update_frame(),
            "case {index}: host must observe dirty frame"
        );
        assert!(
            !app.update_frame(),
            "case {index}: second update must be clean"
        );
        let scale = dpi * ui_scale;
        let viewport = Size::new(width as f32 / scale, height as f32 / scale);
        assert_eq!(app.scene().viewport, viewport);
        let panels = expected_panels(viewport.width);
        let texts = check_scene(&app, panels);
        let pixels = render_frame(&device, &queue, &mut renderer, &app, width, height);
        #[cfg(feature = "slug")]
        assert!(
            renderer.last_frame_slug_bytes() > 0,
            "real font lane must draw"
        );
        check_pixels(&pixels, (width, height), scale, panels, texts);
        if index == 0 {
            first_pixels = Some(pixels.clone());
        } else if index + 1 == case_count {
            assert_eq!(Some(&pixels), first_pixels.as_ref(), "return frame differs");
        }
        if let Some(output) = output {
            let file = std::fs::File::create(output.join(format!("frame-{index:02}.png"))).unwrap();
            let mut png = png::Encoder::new(std::io::BufWriter::new(file), width, height);
            png.set_color(png::ColorType::Rgba);
            png.set_depth(png::BitDepth::Eight);
            png.write_header()
                .unwrap()
                .write_image_data(&pixels)
                .unwrap();
        }
        // Zero-size surface reports must retain the last valid scene and
        // must not queue work; the host skips allocation/presentation here.
        app.set_surface_size(0, height, dpi);
        app.set_surface_size(width, 0, dpi);
        assert!(!app.update_frame(), "minimize must not dirty layout");
        assert_eq!(app.scene().viewport, viewport);
        println!("case={index:02} target={width}x{height} dpi={dpi} ui_scale={ui_scale} logical={:.3}x{:.3} layout={} pixels=pass host_preserved=pass submissions=1",
            viewport.width, viewport.height, if viewport.width >= 768.0 { "row" } else { "column" });
    }
}

// Independent fixture geometry: p-4/gap-4 = 16, h-8 = 32, h-16 = 64, w-64 = 256;
// md:flex-row switches at 768 LOGICAL pixels. No walker used as an oracle.
fn expected_panels(width: f32) -> [Rect; 2] {
    if width >= 768.0 {
        [
            rect(16.0, 64.0, 256.0, 64.0),
            rect(width - 272.0, 64.0, 256.0, 64.0),
        ]
    } else {
        [
            rect(16.0, 64.0, 256.0, 64.0),
            rect(16.0, 144.0, 256.0, 64.0),
        ]
    }
}

fn rect(x: f32, y: f32, width: f32, height: f32) -> Rect {
    Rect::new(Point::new(x, y), Size::new(width, height))
}

fn check_scene(app: &WgpuApp, panels: [Rect; 2]) -> [Rect; 3] {
    let quads: Vec<_> = app
        .scene()
        .primitives
        .iter()
        .filter_map(|p| {
            if let Primitive::Quad(q) = p {
                Some(q.rect)
            } else {
                None
            }
        })
        .collect();
    assert_eq!(quads, panels, "same-frame panel reflow");
    let expected_origins = [
        Point::new(16.0, 16.0),
        Point::new(panels[0].origin.x + 16.0, panels[0].origin.y + 16.0),
        Point::new(panels[1].origin.x + 16.0, panels[1].origin.y + 16.0),
    ];
    let text: Vec<_> = app
        .scene()
        .primitives
        .iter()
        .filter_map(|p| {
            if let Primitive::Text(t) = p {
                Some(t)
            } else {
                None
            }
        })
        .collect();
    assert_eq!(text.len(), 3);
    for (index, t) in text.iter().enumerate() {
        assert_eq!(t.content, ["HOST", "MENU", "READY"][index]);
        assert_eq!(t.rect.origin, expected_origins[index]);
        assert_eq!(t.style.font_size_px, 14.0);
    }
    // Bounded text slots, authored independently of the emitted text rects.
    expected_origins.map(|p| rect(p.x, p.y, 100.0, 32.0))
}

fn render_frame(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    renderer: &mut EmbeddedRenderer,
    app: &WgpuApp,
    width: u32,
    height: u32,
) -> Vec<u8> {
    let extent = wgpu::Extent3d {
        width,
        height,
        depth_or_array_layers: 1,
    };
    let target = device.create_texture(&wgpu::TextureDescriptor {
        label: Some("Host replacement target"),
        size: extent,
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: FORMAT,
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
        view_formats: &[],
    });
    let view = target.create_view(&Default::default());
    let row_bytes = (width * 4).div_ceil(wgpu::COPY_BYTES_PER_ROW_ALIGNMENT)
        * wgpu::COPY_BYTES_PER_ROW_ALIGNMENT;
    let readback = device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("Diagnostic readback"),
        size: u64::from(row_bytes) * u64::from(height),
        usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
        mapped_at_creation: false,
    });
    let mut encoder = device.create_command_encoder(&Default::default());
    drop(encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
        color_attachments: &[Some(wgpu::RenderPassColorAttachment {
            view: &view,
            depth_slice: None,
            resolve_target: None,
            ops: wgpu::Operations {
                load: wgpu::LoadOp::Clear(wgpu::Color {
                    r: 0.0,
                    g: 0.0,
                    b: 1.0,
                    a: 1.0,
                }),
                store: wgpu::StoreOp::Store,
            },
        })],
        ..Default::default()
    }));
    renderer.render_into(
        device,
        queue,
        &mut encoder,
        &view,
        (width, height),
        app.scene(),
        app.text_system().as_ref(),
    );
    // Copy is diagnostic only, after the host pass and UI in the same submission.
    encoder.copy_texture_to_buffer(
        target.as_image_copy(),
        wgpu::TexelCopyBufferInfo {
            buffer: &readback,
            layout: wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(row_bytes),
                rows_per_image: Some(height),
            },
        },
        extent,
    );
    queue.submit([encoder.finish()]);
    let (sender, receiver) = std::sync::mpsc::channel();
    readback
        .slice(..)
        .map_async(wgpu::MapMode::Read, move |result| {
            sender.send(result).unwrap();
        });
    device
        .poll(wgpu::PollType::wait_indefinitely())
        .expect("GPU completion");
    receiver.recv().unwrap().expect("readback map");
    let mapped = readback.slice(..).get_mapped_range().unwrap();
    let pixels = mapped
        .chunks(row_bytes as usize)
        .flat_map(|row| row[..width as usize * 4].iter().copied())
        .collect();
    drop(mapped);
    readback.unmap();
    pixels
}

fn check_pixels(
    pixels: &[u8],
    (width, height): (u32, u32),
    scale: f32,
    panels: [Rect; 2],
    texts: [Rect; 3],
) {
    let mut ink = [0usize; 3];
    let contains = |r: Rect, x: f32, y: f32| {
        x >= r.origin.x
            && y >= r.origin.y
            && x < r.origin.x + r.size.width
            && y < r.origin.y + r.size.height
    };
    for y in 0..height {
        for x in 0..width {
            let lx = (x as f32 + 0.5) / scale;
            let ly = (y as f32 + 0.5) / scale;
            let wanted = if contains(panels[0], lx, ly) {
                [255, 0, 0, 255]
            } else if contains(panels[1], lx, ly) {
                [0, 255, 0, 255]
            } else {
                [0, 0, 255, 255]
            };
            let offset = ((y * width + x) * 4) as usize;
            let actual = &pixels[offset..offset + 4];
            // Bitmap triangle coverage has a one-physical-pixel AA fringe.
            // Keep the guard independent of logical/UI scaling.
            let guard = 1.0 / scale;
            if let Some(slot) = texts.iter().position(|r| {
                contains(
                    rect(
                        r.origin.x - guard,
                        r.origin.y - guard,
                        r.size.width + 2.0 * guard,
                        r.size.height + 2.0 * guard,
                    ),
                    lx,
                    ly,
                )
            }) {
                if actual[..3].iter().all(|v| *v > 128) {
                    ink[slot] += 1;
                }
                assert_eq!(actual[3], 255);
            } else {
                assert_eq!(actual, wanted, "pixel ({x},{y}), scale={scale}");
            }
        }
    }
    for (slot, count) in ink.into_iter().enumerate() {
        assert!(
            count as f32 > 16.0 * scale * scale,
            "missing text in slot {slot}: {count}"
        );
    }
}
