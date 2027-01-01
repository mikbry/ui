//! Card fixture shared by the #464 study and the public canvas API smoke.
#[cfg(target_arch = "wasm32")]
mod browser {
    use mikui_core::components::Mikui;
    use mikui_graphics::scene::{Quad, Text};
    use mikui_graphics::theme::{CardStyle, ShadowStyle};
    use mikui_graphics::types::{
        linear_alpha_for_srgb_blend, CornerRadii, Point, Rect, Size, TextStyle,
    };
    use mikui_graphics::{Color, WgpuRenderCtx, WgpuRenderOutcome, WgpuRenderable, WgpuTheme};
    use mikui_web::canvas::{CanvasHandle, CanvasRenderMode};
    use wasm_bindgen::prelude::*;

    /// The probe's own two shadow layers: black on a light surface, a faint
    /// white overlay on a dark one.
    fn shadowed_card(theme: &WgpuTheme) -> CardStyle {
        let surface = theme.tokens.surface;
        let luma = 0.2126 * surface.r + 0.7152 * surface.g + 0.0722 * surface.b;
        let color = if luma < 0.5 {
            let white = Color::rgb(1.0, 1.0, 1.0);
            let alpha = linear_alpha_for_srgb_blend(white, surface, 0.02 * (0.1 / 0.35));
            white.with_alpha(alpha / 0.6)
        } else {
            Color::rgba(0.0, 0.0, 0.0, 0.1 / 0.6)
        };
        let layer = |blur_radius, spread| ShadowStyle {
            color,
            blur_radius,
            spread,
            offset_x: 0.0,
            offset_y: 1.0,
        };
        CardStyle {
            corner_radius: 14.0,
            shadow: Some([layer(3.0, 0.0), layer(2.0, -1.0)]),
            ..theme.card()
        }
    }

    struct Probe {
        shadow: bool,
        feature_witnesses: bool,
        opacity_layer: bool,
    }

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
            let style = if self.shadow {
                shadowed_card(ctx.theme)
            } else {
                ctx.theme.card()
            };
            mikui_graphics::components::card(ctx.scene, rect(16.0, 16.0, 112.0, 72.0), style);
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
            if self.feature_witnesses {
                ctx.scene.text(Text {
                    rect: rect(136.0, 24.0, 52.0, 24.0),
                    content: "Card".into(),
                    style: TextStyle {
                        font_size_px: 18.0,
                        line_height_px: 24.0,
                        ..ctx.theme.body_style()
                    },
                });
            }
            if self.opacity_layer {
                let area = rect(144.0, 80.0, 24.0, 24.0);
                ctx.scene.push_layer_with_opacity(area, 0.0);
                ctx.scene.quad(Quad {
                    rect: area,
                    fill: Color::rgb(1.0, 0.0, 0.0),
                    corner_radii: CornerRadii::all(0.0),
                    stroke: None,
                });
                ctx.scene.pop_layer();
            }
            Ok(WgpuRenderOutcome::ChildrenHandled)
        }
    }

    fn probe_app(probe: Probe) -> (Mikui, mikui_graphics::WgpuRendererRegistry) {
        let mut core = Mikui::new();
        let root = core.tree().root();
        core.tree_mut()
            .push_custom(root, "precision-464", serde_json::Value::Null, "w-48 h-32")
            .unwrap();
        let mut registry = mikui_graphics::WgpuRendererRegistry::with_defaults();
        registry.register(probe);
        (core, registry)
    }

    fn theme(dark: bool, opaque: bool) -> WgpuTheme {
        let mut theme = if dark {
            WgpuTheme::dark()
        } else {
            WgpuTheme::light()
        };
        if opaque {
            theme.tokens.surface = theme.tokens.surface.with_alpha(1.0);
        }
        theme
    }

    #[wasm_bindgen]
    pub async fn mount(canvas: web_sys::HtmlCanvasElement, dark: bool) -> Result<(), JsValue> {
        let (core, registry) = probe_app(Probe {
            shadow: true,
            feature_witnesses: false,
            opacity_layer: false,
        });
        // Keep the handle alive for the lifetime of this disposable page.
        let handle = mikui_web::canvas::mount(
            canvas,
            core,
            registry,
            theme(dark, false),
            Box::new(mikui_text::BitmapTextSystem::new()),
            None,
            None,
            None,
        )
        .await?;
        std::mem::forget(handle);
        Ok(())
    }

    #[wasm_bindgen]
    pub struct ProductionProbe(CanvasHandle);

    #[wasm_bindgen]
    impl ProductionProbe {
        pub fn uses_readable_srgb(&self) -> bool {
            self.0.active_render_mode() == CanvasRenderMode::ReadableSrgb
        }

        pub fn set_theme(&self, dark: bool, opaque: bool) {
            self.0.set_theme(theme(dark, opaque));
        }

        pub fn slug_bytes(&self) -> usize {
            self.0.debug_last_frame_slug_bytes()
        }
    }

    #[wasm_bindgen]
    pub async fn mount_production(
        canvas: web_sys::HtmlCanvasElement,
        readable: bool,
        shadow: bool,
        opacity_layer: bool,
        slug: bool,
    ) -> Result<ProductionProbe, JsValue> {
        let (core, registry) = probe_app(Probe {
            shadow,
            feature_witnesses: true,
            opacity_layer,
        });
        let (text_system, font): (Box<dyn mikui_text::TextSystem>, _) = if slug {
            const ABEL: &[u8] =
                include_bytes!("../../../crates/text/tests/fixtures/abel/Abel-Regular.ttf");
            let mut text = mikui_text::CompositeTextSystem::new();
            let font = text
                .register_sfnt_face(std::sync::Arc::from(ABEL), 0)
                .unwrap();
            (Box::new(text), Some(font))
        } else {
            (Box::new(mikui_text::BitmapTextSystem::new()), None)
        };
        let handle = if readable {
            mikui_web::canvas::mount_with_render_mode(
                canvas,
                core,
                registry,
                theme(true, true),
                text_system,
                font,
                None,
                None,
                CanvasRenderMode::ReadableSrgb,
            )
            .await?
        } else {
            mikui_web::canvas::mount(
                canvas,
                core,
                registry,
                theme(true, true),
                text_system,
                font,
                None,
                None,
            )
            .await?
        };
        Ok(ProductionProbe(handle))
    }
}
