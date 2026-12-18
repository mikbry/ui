//! Measurement-only #452 audit of the existing scrollbar track.
use mikui_graphics::types::{CornerRadii, Point, Primitive, Quad, Rect};
use mikui_graphics::{Color, Scene, Size};

pub const WIDTH: u32 = 128;
pub const HEIGHT: u32 = 64;

/// The production scrollbar atom and theme resolver, with a track-free control.
/// Keep the thumb in both scenes, outside the sampled track interior.
pub fn scene(dark: bool, background: u8, include_track: bool) -> Scene {
    let theme = if dark {
        mikui_graphics::theme::WgpuTheme::dark()
    } else {
        mikui_graphics::theme::WgpuTheme::light()
    };
    let style = theme.scrollbar();
    let bg = Color::from_srgb(
        background as f32 / 255.0,
        background as f32 / 255.0,
        background as f32 / 255.0,
    );
    let size = Size::new(WIDTH as f32, HEIGHT as f32);
    let mut scene = Scene::new(size);
    scene.primitives.push(Primitive::Quad(Quad {
        rect: Rect::new(Point::new(0.0, 0.0), size),
        fill: bg,
        corner_radii: CornerRadii::all(0.0),
        stroke: None,
    }));
    mikui_graphics::components::scrollbar(
        &mut scene,
        Rect::new(Point::new(24.0, 8.0), Size::new(10.0, 48.0)),
        Rect::new(Point::new(26.0, 9.0), Size::new(7.0, 24.0)),
        &style,
    );
    if !include_track {
        scene.primitives.remove(1);
    }
    scene
}

#[cfg(target_arch = "wasm32")]
mod browser {
    use super::*;
    use mikui_graphics::{EmbeddedColorSpace, EmbeddedRenderer};
    use mikui_text::BitmapTextSystem;
    use wasm_bindgen::prelude::*;

    /// Dedicated host surface; does not mount or modify mikui-web's canvas host.
    #[wasm_bindgen]
    pub async fn paint(
        canvas: web_sys::HtmlCanvasElement,
        dark: bool,
        background: u8,
        include_track: bool,
    ) -> Result<String, JsValue> {
        canvas.set_width(WIDTH);
        canvas.set_height(HEIGHT);
        let instance = wgpu::Instance::new(wgpu::InstanceDescriptor {
            backends: wgpu::Backends::BROWSER_WEBGPU,
            ..wgpu::InstanceDescriptor::new_without_display_handle()
        });
        let surface = instance
            .create_surface(wgpu::SurfaceTarget::Canvas(canvas))
            .map_err(|e| JsValue::from_str(&e.to_string()))?;
        let adapter = instance
            .request_adapter(&wgpu::RequestAdapterOptions {
                compatible_surface: Some(&surface),
                ..Default::default()
            })
            .await
            .map_err(|e| JsValue::from_str(&e.to_string()))?;
        let (device, queue) = adapter
            .request_device(&wgpu::DeviceDescriptor::default())
            .await
            .map_err(|e| JsValue::from_str(&e.to_string()))?;
        let config = surface
            .get_default_config(&adapter, WIDTH, HEIGHT)
            .expect("surface config");
        assert!(
            !config.format.is_srgb(),
            "audit models the shipped encoded canvas target"
        );
        surface.configure(&device, &config);
        let frame = match surface.get_current_texture() {
            wgpu::CurrentSurfaceTexture::Success(frame)
            | wgpu::CurrentSurfaceTexture::Suboptimal(frame) => frame,
            other => return Err(JsValue::from_str(&format!("canvas frame: {other:?}"))),
        };
        let view = frame.texture.create_view(&Default::default());
        let scene = scene(dark, background, include_track);
        let mut renderer =
            EmbeddedRenderer::new(&device, config.format, EmbeddedColorSpace::EncodedUnorm);
        let mut encoder = device.create_command_encoder(&Default::default());
        renderer.render_into(
            &device,
            &queue,
            &mut encoder,
            &view,
            (WIDTH, HEIGHT),
            &scene,
            &BitmapTextSystem::new(),
        );
        queue.submit(Some(encoder.finish()));
        queue.present(frame);
        Ok(format!(
            "{:?}; format={:?}; color_space=EncodedUnorm",
            adapter.get_info(),
            config.format
        ))
    }
}
