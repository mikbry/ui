#![cfg(all(target_arch = "wasm32", feature = "webgpu"))]

use mikui_core::components::{
    Button, InputGroup, InputGroupAlign, Kbd, KbdGroup, Mikui, Popover, TextField, Tooltip,
};
use mikui_graphics::{WgpuRendererRegistry, WgpuTheme};
use mikui_runtime::{NodeKind, TextFieldKind};
use mikui_web::utils::document;
use wasm_bindgen::{prelude::*, JsCast};
use wasm_bindgen_test::*;
use web_sys::{HtmlCanvasElement, KeyboardEvent, KeyboardEventInit};

wasm_bindgen_test_configure!(run_in_browser);

#[wasm_bindgen(inline_js = "
export function click_canvas(canvas, x, y) {
    for (const type of ['pointerdown', 'pointerup']) {
        canvas.dispatchEvent(new PointerEvent(type, {
            bubbles: true, cancelable: true, isPrimary: true,
            pointerId: 1, pointerType: 'mouse', button: 0,
            buttons: type === 'pointerdown' ? 1 : 0, clientX: x, clientY: y,
        }));
    }
}
")]
extern "C" {
    fn click_canvas(canvas: &HtmlCanvasElement, x: f32, y: f32);
}

#[wasm_bindgen_test]
async fn popover_keycap_click_focuses_the_named_editor_and_tab_advances() {
    let doc = document();
    let canvas: HtmlCanvasElement = doc.create_element("canvas").unwrap().dyn_into().unwrap();
    canvas
        .style()
        .set_css_text("width:480px;height:340px;display:block");
    doc.body().unwrap().append_child(&canvas).unwrap();
    let core = Mikui::new().child(
        Popover::new("Open filters", "Filters")
            .child(Tooltip::shortcut(
                Button::new("Save").on_press(|| {}),
                "Save changes",
                KbdGroup::new().key("S"),
            ))
            .child(
                InputGroup::new(TextField::new("").accessible_name("Search filter"))
                    .addon_kbd(InputGroupAlign::InlineEnd, Kbd::new("/")),
            )
            .child(TextField::new("").accessible_name("Category"))
            .child(
                InputGroup::new(TextField::new("").kind(TextFieldKind::File).disabled(true))
                    .addon_kbd(InputGroupAlign::InlineEnd, Kbd::new("F")),
            ),
    );
    let handle = mikui_web::canvas::mount(
        canvas.clone(),
        core,
        WgpuRendererRegistry::with_defaults(),
        WgpuTheme::default(),
        Box::new(mikui_text::BitmapTextSystem::new()),
        None,
        None,
        None,
    )
    .await
    .unwrap();
    canvas.focus().unwrap();

    let click = |name: &str| {
        let point = handle
            .inspect(|tree, layouts| {
                let id = tree
                    .nodes()
                    .find(|node| match &node.kind {
                        NodeKind::Button(button) => button.label == name,
                        NodeKind::Custom { type_name, props } if type_name == "kbd" => {
                            props["label"] == name
                        }
                        _ => false,
                    })?
                    .id;
                layouts
                    .iter()
                    .find(|layout| layout.node == id)
                    .map(|layout| layout.rect.center())
            })
            .unwrap_or_else(|| panic!("expected visible click target {name:?}"));
        let canvas_rect = canvas.get_bounding_client_rect();
        click_canvas(
            &canvas,
            point.x + canvas_rect.x() as f32,
            point.y + canvas_rect.y() as f32,
        );
    };
    let focused_editor = |name: &str| {
        let proxy = doc.active_element().unwrap();
        assert!(proxy.has_attribute("data-mikui-canvas-text-input"));
        assert_eq!(proxy.get_attribute("aria-label").as_deref(), Some(name));
        assert!(!canvas.has_attribute("role"));
    };
    click("Open filters");
    // A description trigger retains the popover and its place in Tab order.
    click("Save");
    assert_eq!(handle.debug_focused_control(), "Button: Save");
    // A disabled file picker cannot take keyboard focus. A subsequent
    // redraw must leave the popover open and its other inputs usable.
    click("F");
    canvas
        .dispatch_event(&web_sys::PointerEvent::new("pointermove").unwrap())
        .unwrap();
    click("/");
    focused_editor("Search filter");

    let tab = KeyboardEventInit::new();
    tab.set_key("Tab");
    tab.set_bubbles(true);
    tab.set_cancelable(true);
    canvas
        .dispatch_event(&KeyboardEvent::new_with_keyboard_event_init_dict("keydown", &tab).unwrap())
        .unwrap();
    focused_editor("Category");

    drop(handle);
    canvas.remove();
}
