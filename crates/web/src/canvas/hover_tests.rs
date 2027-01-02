//! What a pointer that stands still hovers when the canvas moves under it.

use mikui_core::components::{Badge, BadgeVariant, Button, Mikui as CoreMikui, ScrollArea, View};
use wasm_bindgen_test::wasm_bindgen_test;

use super::*;

/// A control at the top of a Scroll Area, the pointer on it: the canvas, its
/// handle, the control and the pointer's place.
async fn hovering(control: View) -> (HtmlCanvasElement, CanvasHandle, NodeId, Point) {
    let document = crate::utils::document();
    let canvas: HtmlCanvasElement = document.create_element("canvas").unwrap().unchecked_into();
    canvas
        .style()
        .set_css_text("position:fixed;top:0;left:0;width:400px;height:400px");
    document.body().unwrap().append_child(&canvas).unwrap();
    let rows = control.child(View::new().class("w-10 h-150 shrink-0"));
    let handle = mount(
        canvas.clone(),
        CoreMikui::new().child(ScrollArea::new().class("w-48 h-36").child(rows)),
        WgpuRendererRegistry::with_defaults(),
        WgpuTheme::default(),
        Box::new(mikui_text::BitmapTextSystem::new()),
        None,
        None,
        None,
    )
    .await
    .unwrap();
    let (node, at) = {
        let mut app = handle.inner.borrow_mut();
        let tree = app.core.tree();
        let is_control = |id| match tree.get(id).map(|node| &node.kind) {
            Some(NodeKind::Custom { type_name, .. }) => type_name == "badge",
            Some(NodeKind::Button(_)) => true,
            _ => false,
        };
        let found = app.layouts.iter().find(|layout| is_control(layout.node));
        let found = found.expect("the control is laid out");
        let (node, rect) = (found.node, found.rect);
        let at = Point::new(
            rect.origin.x + rect.size.width / 2.0,
            rect.origin.y + rect.size.height / 2.0,
        );
        let scale = app.device_pixel_ratio;
        app.on_pointer_move(f64::from(at.x) * scale, f64::from(at.y) * scale, 1, 0);
        app.rebuild_and_render();
        (node, at)
    };
    (canvas, handle, node, at)
}

fn wheel(app: &mut CanvasApp, at: Point, down: f64) {
    let scale = app.device_pixel_ratio;
    let (x, y) = (f64::from(at.x) * scale, f64::from(at.y) * scale);
    assert!(app.on_wheel(x, y, 0.0, down, 0, false), "it scrolls");
}

#[wasm_bindgen_test]
async fn a_wheel_under_a_still_pointer_takes_a_buttons_hover_and_gives_it_back() {
    let (canvas, handle, node, at) = hovering(View::new().child(Button::new("New"))).await;
    let mut app = handle.inner.borrow_mut();
    assert_eq!(app.interaction.hovered_node, Some(node));
    wheel(&mut app, at, 200.0);
    assert_eq!(app.interaction.hovered_node, None);
    wheel(&mut app, at, -200.0);
    assert_eq!(app.interaction.hovered_node, Some(node));
    canvas.remove();
}

#[wasm_bindgen_test]
async fn a_wheel_under_a_still_pointer_takes_a_badges_hover_and_gives_it_back() {
    let badge = Badge::new("New").variant(BadgeVariant::Ghost).nova();
    let (canvas, handle, _, at) = hovering(View::new().child(badge)).await;
    let mut app = handle.inner.borrow_mut();
    // No walk is owed when the registry hovers what is under `cursor` already.
    let hovers = |app: &CanvasApp, cursor: Option<Point>| {
        !app.registry
            .hover_passive(app.core.tree(), &app.hit_tests, cursor, |_| true)
    };
    wheel(&mut app, at, 200.0);
    assert!(hovers(&app, None), "the badge has left the pointer");
    wheel(&mut app, at, -200.0);
    assert!(hovers(&app, Some(at)), "the badge is back");
    assert!(!hovers(&app, None), "and it was hovered");
    canvas.remove();
}
