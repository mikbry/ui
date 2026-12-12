//! Isolated #464 fixture. All format/MSAA interception lives in the study JS.
//! The production canvas host, tokens and renderer defaults are unchanged.
#[cfg(target_arch = "wasm32")]
mod browser {
    use mikui_core::components::Mikui;
    use mikui_wgpu::types::{CornerRadii, Point, Quad, Rect, Size};
    use mikui_wgpu::{Color, WgpuRenderCtx, WgpuRenderOutcome, WgpuRenderable};
    use wasm_bindgen::prelude::*;

    struct Probe;

    impl WgpuRenderable for Probe {
        fn type_name(&self) -> &str {
            "precision-464"
        }

        fn render(
            &self,
            _node: &mikui_runtime::Node,
            _props: &serde_json::Value,
            ctx: &mut WgpuRenderCtx<'_>,
        ) -> Result<WgpuRenderOutcome, mikui_core::error::MikuiError> {
            let rect = |x, y, w, h| Rect::new(Point::new(x, y), Size::new(w, h));
            mikui_wgpu::components::card(
                ctx.scene,
                rect(16.0, 16.0, 112.0, 72.0),
                ctx.theme.card_elevated(),
            );
            let mut quad = |rect, fill| {
                ctx.scene.quad(Quad {
                    rect,
                    fill,
                    corner_radii: CornerRadii::all(0.0),
                    stroke: None,
                });
            };
            // Same authored colors at every storage/encoding boundary.
            quad(
                rect(16.0, 104.0, 24.0, 16.0),
                Color::rgba(0.0, 0.0, 0.0, 0.1),
            );
            quad(
                rect(48.0, 104.0, 24.0, 16.0),
                Color::rgba(1.0, 1.0, 1.0, 0.5),
            );
            quad(rect(80.0, 104.0, 24.0, 16.0), Color::rgb(0.5, 0.5, 0.5));
            Ok(WgpuRenderOutcome::ChildrenHandled)
        }
    }

    #[wasm_bindgen]
    pub async fn mount(canvas: web_sys::HtmlCanvasElement, dark: bool) -> Result<(), JsValue> {
        let mut core = Mikui::new();
        let root = core.tree().root();
        core.tree_mut()
            .push_custom(root, "precision-464", serde_json::Value::Null, "w-48 h-32")
            .unwrap();
        let mut registry = mikui_wgpu::WgpuRendererRegistry::with_defaults();
        registry.register(Probe);
        let theme = if dark {
            mikui_wgpu::WgpuTheme::dark()
        } else {
            mikui_wgpu::WgpuTheme::light()
        };
        // Keep the handle alive for the lifetime of this disposable page.
        let handle = mikui_web::canvas::mount(
            canvas,
            core,
            registry,
            theme,
            Box::new(mikui_text::BitmapTextSystem::new()),
            None,
            None,
            None,
        )
        .await?;
        std::mem::forget(handle);
        Ok(())
    }
}
