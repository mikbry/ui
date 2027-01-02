use mikui_graphics::scene::{ImageSource, PlacedImage};
use mikui_graphics::{Color, CornerRadii, Mikui, Point, Rect, Size, WgpuApp};
use mikui_svg::{parse_svg, Document};
use mikui_wgpu::{svg_path_paints, SlugAdapter};
use winit::application::ApplicationHandler;
use winit::event::WindowEvent;
use winit::event_loop::{ActiveEventLoop, EventLoop};
use winit::window::WindowId;

const SUNSET: &str = include_str!("sunset.svg");
const TEXTURE_SCALE: u32 = 2;
const FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Rgba8UnormSrgb;

pub(super) fn run(app: Mikui) -> Result<(), Box<dyn std::error::Error>> {
    let document = parse_svg(SUNSET)?;
    let mut showcase = Showcase {
        app: app
            .into_app()
            .with_headless(std::env::var_os("HEADLESS").is_some()),
        document: Some(document),
    };
    EventLoop::new()?.run_app(&mut showcase)?;
    Ok(())
}

struct Showcase {
    app: WgpuApp,
    document: Option<Document>,
}

impl ApplicationHandler for Showcase {
    fn resumed(&mut self, event_loop: &ActiveEventLoop) {
        mikui_graphics::winit_loop::WinitLoop::resumed(&mut self.app, event_loop);
        let Some(renderer) = self.app.renderer() else {
            return;
        };
        let (Some(device), Some(queue)) = (renderer.device(), renderer.queue()) else {
            return;
        };
        let Some(document) = self.document.take() else {
            return;
        };
        let view_box = document.view_box.expect("the bundled sunset has a viewBox");
        let viewport = [view_box.width, view_box.height];
        let texture = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("vector-showcase SVG art"),
            size: wgpu::Extent3d {
                width: view_box.width as u32 * TEXTURE_SCALE,
                height: view_box.height as u32 * TEXTURE_SCALE,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: FORMAT,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING,
            view_formats: &[],
        });
        let view = texture.create_view(&wgpu::TextureViewDescriptor::default());
        let color = Color::rgba(0.10, 0.09, 0.17, 1.0).to_linear_rgba();
        let target = SvgTarget {
            view: &view,
            format: FORMAT,
            viewport,
            pixel_ratio: TEXTURE_SCALE as f32,
            clear: wgpu::Color {
                r: f64::from(color[0]),
                g: f64::from(color[1]),
                b: f64::from(color[2]),
                a: 1.0,
            },
        };
        draw_svg(device, queue, &document, target);

        // The texture has an opaque backdrop, so its antialiased SVG edges
        // are already composited when the scene's image lane samples it.
        let handle = self.app.register_texture(&view).expect("renderer is live");
        let mut scene = self.app.scene().clone();
        scene.image(PlacedImage {
            rect: Rect::new(
                Point::new(705.0, 420.0),
                Size::new(viewport[0], viewport[1]),
            ),
            uv_min: [0.0, 0.0],
            uv_max: [1.0, 1.0],
            corner_radii: CornerRadii::all(0.0),
            source: ImageSource::Host(handle.0),
        });
        mikui_graphics::components::label(
            &mut scene,
            Rect::new(Point::new(705.0, 572.0), Size::new(viewport[0], 24.0)),
            "SVG gradients",
            super::row_label_style(),
        );
        self.app.set_scene(scene);
    }

    fn window_event(&mut self, event_loop: &ActiveEventLoop, id: WindowId, event: WindowEvent) {
        mikui_graphics::winit_loop::WinitLoop::window_event(&mut self.app, event_loop, id, event);
    }

    fn about_to_wait(&mut self, event_loop: &ActiveEventLoop) {
        mikui_graphics::winit_loop::WinitLoop::about_to_wait(&mut self.app, event_loop);
    }
}

struct SvgTarget<'a> {
    view: &'a wgpu::TextureView,
    format: wgpu::TextureFormat,
    viewport: [f32; 2],
    pixel_ratio: f32,
    clear: wgpu::Color,
}

fn draw_svg(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    document: &Document,
    target: SvgTarget<'_>,
) {
    let origin = document
        .view_box
        .map_or([0.0, 0.0], |v| [-v.min_x, -v.min_y]);
    let paints = svg_path_paints(&document.shapes, origin, 1.0);
    let adapter = SlugAdapter::new(device, target.format, 1);
    let prepared =
        adapter.prepare_path_paints(device, queue, target.viewport, target.pixel_ratio, &paints);
    let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor::default());
    {
        let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: target.view,
                depth_slice: None,
                resolve_target: None,
                ops: wgpu::Operations {
                    load: wgpu::LoadOp::Clear(target.clear),
                    store: wgpu::StoreOp::Store,
                },
            })],
            ..Default::default()
        });
        if let Some(prepared) = &prepared {
            adapter.draw(&mut pass, prepared);
        }
    }
    queue.submit([encoder.finish()]);
}

#[cfg(test)]
mod tests {
    use super::*;
    use mikui_svg::GradientKind;
    use mikui_vector::PathPaint;

    #[test]
    fn sunset_lowers_to_linear_and_radial_fills_and_a_gradient_stroke() {
        let doc = parse_svg(SUNSET).unwrap();
        let paints = svg_path_paints(&doc.shapes, [0.0, 0.0], 1.0);
        assert_eq!(paints.len(), 7);
        let PathPaint::Gradient(sky) = &paints[0] else {
            panic!("expected sky gradient")
        };
        assert!(sky.stroke.is_none());
        assert!(matches!(sky.gradient.kind, GradientKind::Linear { .. }));
        let PathPaint::Gradient(sun) = &paints[1] else {
            panic!("expected sun gradient")
        };
        assert!(sun.stroke.is_none());
        assert!(matches!(sun.gradient.kind, GradientKind::Radial { .. }));
        let PathPaint::Gradient(stream) = &paints[6] else {
            panic!("expected stream gradient")
        };
        assert!(stream.stroke.is_some());
        assert!(matches!(stream.gradient.kind, GradientKind::Linear { .. }));
    }

    #[cfg(feature = "gpu-tests")]
    #[test]
    fn large_gradient_fits_a_64_kib_storage_binding() {
        let stops = "<stop offset=\"0\" stop-color=\"#f00\"/>".repeat(3272);
        let document = parse_svg(&format!(
            r#"<svg viewBox="0 0 64 64">
                <defs><linearGradient id="l">{stops}</linearGradient></defs>
                <path d="M4 4 H8 V8 H4 Z M56 56 H60 V60 H56 Z" fill="url(#l)"/>
            </svg>"#
        ))
        .unwrap();
        let paints = svg_path_paints(&document.shapes, [0.0, 0.0], 1.0);
        let [PathPaint::Gradient(paint)] = paints.as_slice() else {
            panic!("expected exactly one gradient")
        };
        assert_eq!(paint.gradient.stops.len(), 3272);

        let render = |limits| {
            let renderer = mikui_graphics::OffscreenRenderer::with_limits(
                wgpu::Backends::PRIMARY,
                64,
                64,
                limits,
            )
            .expect("an offscreen WebGPU device");
            draw_svg(
                renderer.device(),
                renderer.queue(),
                &document,
                SvgTarget {
                    view: renderer.view(),
                    format: renderer.format(),
                    viewport: [64.0, 64.0],
                    pixel_ratio: 1.0,
                    clear: wgpu::Color::BLACK,
                },
            );
            renderer.read_rgba().unwrap()
        };
        let pixels = render(wgpu::Limits {
            max_storage_buffer_binding_size: 64 * 1024,
            ..Default::default()
        });
        assert_eq!(pixels, render(wgpu::Limits::default()));
        let at = |x: usize, y: usize| &pixels[(64 * y + x) * 4..][..4];
        assert_eq!(at(6, 6), [255, 0, 0, 255]);
        assert_eq!(at(58, 58), [255, 0, 0, 255]);
        assert_eq!(at(32, 32), [0, 0, 0, 255]);
    }

    #[cfg(feature = "gpu-tests")]
    #[test]
    fn slug_renders_gradient_stops_strokes_and_ellipses() {
        let document = parse_svg(
            r##"
            <svg viewBox="0 0 64 64">
              <defs>
                <linearGradient id="l">
                  <stop offset=".25" stop-color="#f00"/>
                  <stop offset=".5" stop-color="#f00"/>
                  <stop offset=".5" stop-color="#00f" stop-opacity=".5"/>
                  <stop offset=".75" stop-color="#00f" stop-opacity=".5"/>
                </linearGradient>
                <radialGradient id="r">
                  <stop offset=".15" stop-color="#fff"/>
                  <stop offset="1" stop-color="#000"/>
                </radialGradient>
              </defs>
              <rect x="8" y="8" width="48" height="12" fill="url(#l)"/>
              <rect x="9" y="9" width="6" height="6" fill="#0f0" opacity=".5"/>
              <path d="M8 28 H56 V36" fill="none" stroke="url(#l)" stroke-width="4"/>
              <rect width="24" height="8" fill="url(#r)" transform="translate(8 40) scale(2)"/>
            </svg>
        "##,
        )
        .unwrap();
        let renderer =
            mikui_graphics::OffscreenRenderer::with_backends(wgpu::Backends::PRIMARY, 64, 64)
                .expect("an offscreen WebGPU device");
        draw_svg(
            renderer.device(),
            renderer.queue(),
            &document,
            SvgTarget {
                view: renderer.view(),
                format: renderer.format(),
                viewport: [64.0, 64.0],
                pixel_ratio: 1.0,
                clear: wgpu::Color::BLACK,
            },
        );
        let pixels = renderer.read_rgba().unwrap();
        let at = |x: usize, y: usize| -> [u8; 4] {
            let i = (64 * y + x) * 4;
            pixels[i..i + 4].try_into().unwrap()
        };
        assert_eq!(at(4, 14), [0, 0, 0, 255]);
        assert_eq!(at(17, 14), [255, 0, 0, 255]);
        assert_eq!(at(31, 14), at(17, 14));
        let blue = at(51, 14);
        assert_eq!(at(33, 14), blue);
        assert!(blue[2].abs_diff(128) <= 1 && blue[0] == 0 && blue[1] == 0);
        let overlap = at(11, 11);
        assert!(overlap[0].abs_diff(128) <= 1 && overlap[1].abs_diff(128) <= 1);
        assert_eq!(at(17, 28), at(17, 14));
        assert_eq!(at(51, 28), blue);
        assert_eq!(at(17, 34), [0, 0, 0, 255]);

        assert_eq!(at(32, 48), [255; 4]);
        let horizontal = at(44, 48)[0];
        let vertical = at(32, 52)[0];
        assert!((25..100).contains(&horizontal));
        assert!(horizontal.abs_diff(vertical) < 20);
    }
}
