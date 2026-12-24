//! Code outside the crate can construct the context a custom renderer takes,
//! as a renderer's own unit tests do. A private field would not compile here.

use std::collections::HashMap;

use mikui_core::components::{Accordion, AccordionItem, Mikui};
use mikui_graphics::types::{Color, Size};
use mikui_graphics::{BlendSpace, Scene, WgpuRenderCtx, WgpuRendererRegistry, WgpuTheme};
use mikui_text::BitmapTextSystem;

#[test]
fn a_renderer_context_is_constructible_from_outside() {
    let core = Mikui::new().child(Accordion::new().item(AccordionItem::new("One")));
    let registry = WgpuRendererRegistry::with_defaults();
    let theme = WgpuTheme::default();
    let text_system = BitmapTextSystem::new();
    let mut scene = Scene::new(Size::new(400., 300.));
    let mut hits = Vec::new();
    let (offsets, lens, viewports) = (HashMap::new(), HashMap::new(), HashMap::new());
    let ctx = WgpuRenderCtx {
        tree: core.tree(),
        registry: &registry,
        scene: &mut scene,
        theme: &theme,
        hits: &mut hits,
        viewport_width: 400.,
        cursor_y: 0.,
        content_x: 0.,
        resolved_size: None,
        current_foreground: Color::TRANSPARENT,
        current_background: Color::TRANSPARENT,
        blend_space: BlendSpace::Linear,
        supports_disabled_layers: false,
        text_system: &text_system,
        scroll_offsets: &offsets,
        scroll_content_lens: &lens,
        scroll_viewports: &viewports,
        hovered_node: None,
        armed_node: None,
        highlighted_node: None,
        focused_node: None,
        slug_font_id: None,
        caret_visible: true,
        focus_ring_fade_delta: 1.,
    };
    assert!(ctx.hits.is_empty() && ctx.scene.primitives.is_empty());
}
