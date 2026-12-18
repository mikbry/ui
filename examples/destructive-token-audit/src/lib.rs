//! Measurement-only #452 fixture. No production recipe selects the candidate.
use mikui_core::components::{Button, Mikui};
use mikui_core::headless::ButtonVariant;
use mikui_graphics::types::{
    linear_alpha_for_srgb_blend, CornerRadii, Point, Primitive, Quad, Rect,
};
use mikui_graphics::{
    walk_app_tree, BlendSpace, Color, Scene, Size, WalkOptions, WgpuRendererRegistry,
};
use mikui_text::BitmapTextSystem;
use std::collections::HashMap;

pub const WIDTH: u32 = 128;
pub const HEIGHT: u32 = 64;

/// Extract only the button fill: text, shadow and edge parity are out of scope.
/// Baseline uses the actual public walker, including hover/held resolution.
pub fn scene(dark: bool, background: u8, state: u8, candidate: bool, space: BlendSpace) -> Scene {
    assert!(state <= 2);
    let theme = if dark {
        mikui_graphics::theme::WgpuTheme::dark()
    } else {
        mikui_graphics::theme::WgpuTheme::light()
    };
    let bg = Color::from_srgb(
        background as f32 / 255.0,
        background as f32 / 255.0,
        background as f32 / 255.0,
    );
    let app = Mikui::new().child(Button::new("").variant(ButtonVariant::Destructive));
    let id = app.tree().get(app.tree().root()).unwrap().children[0];
    let text = BitmapTextSystem::new();
    let offsets = HashMap::new();
    let options = WalkOptions {
        viewport: Size::new(WIDTH as f32, HEIGHT as f32),
        theme,
        text_system: &text,
        slug_font_id: None,
        slug_font_id_bold: None,
        slug_font_id_medium: None,
        caret_visible: true,
        focus_ring_fade_delta: 1.0,
        scroll_offsets: &offsets,
        hovered_node: (state != 0).then_some(id),
        armed_node: (state == 2).then_some(id),
        focused_node: None,
        root_backdrop: Some(bg),
        blend_space: space,
    };
    let out = walk_app_tree(app.tree(), &WgpuRendererRegistry::with_defaults(), &options).unwrap();
    let mut button = out
        .scene
        .primitives
        .iter()
        .find_map(|p| match p {
            Primitive::Quad(q) if q.fill.a > 0.0 => Some(*q),
            _ => None,
        })
        .expect("button fill quad");
    assert_eq!(button.rect.size, Size::new(64.0, 36.0));
    button.rect.origin = Point::new(8.0, 8.0);
    button.corner_radii = CornerRadii::all(0.0);
    button.stroke = None;
    if candidate {
        // Experiment: match CSS's alpha replacement, then use the existing
        // single-alpha approximation. Deliberately keep this outside runtime.
        let alpha = if dark {
            0.6
        } else if state == 0 {
            1.0
        } else {
            0.9
        };
        let mut fill = theme.tokens.destructive.with_alpha(alpha);
        if space == BlendSpace::Linear {
            fill.a = linear_alpha_for_srgb_blend(fill, bg, alpha);
        }
        button.fill = fill;
    }
    let mut scene = Scene::new(options.viewport);
    scene.primitives.push(Primitive::Quad(Quad {
        rect: Rect::new(Point::new(0.0, 0.0), options.viewport),
        fill: bg,
        corner_radii: CornerRadii::all(0.0),
        stroke: None,
    }));
    scene.primitives.push(Primitive::Quad(button));
    scene
}

#[cfg(target_arch = "wasm32")]
mod browser {
    use super::*;
    use mikui_graphics::{EmbeddedColorSpace, EmbeddedRenderer};
    use wasm_bindgen::prelude::*;

    /// Dedicated host surface; does not mount or modify mikui-web's canvas host.
    #[wasm_bindgen]
    pub async fn paint(
        canvas: web_sys::HtmlCanvasElement,
        dark: bool,
        background: u8,
        state: u8,
        candidate: bool,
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
        let scene = scene(dark, background, state, candidate, BlendSpace::SrgbDirect);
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
            "{:?}; format={:?}; color_space=EncodedUnorm; blend=SrgbDirect",
            adapter.get_info(),
            config.format
        ))
    }
}
