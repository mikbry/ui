#![cfg(all(target_arch = "wasm32", feature = "webgpu"))]
//! Presses and keys on the tabs of `Tabs` in the canvas.

use mikui_core::components::tabs::{self, TabsReading};
use mikui_core::components::{Mikui, TabItem, Tabs, TabsOrientation, Text};
use mikui_graphics::{WgpuRendererRegistry, WgpuTheme};
use mikui_runtime::NodeId;
use mikui_web::canvas::CanvasHandle;
use mikui_web::document;
use wasm_bindgen::JsCast;
use wasm_bindgen_test::*;
use web_sys::HtmlCanvasElement;

wasm_bindgen_test_configure!(run_in_browser);

struct Mounted {
    canvas: HtmlCanvasElement,
    handle: CanvasHandle,
    tabs: NodeId,
}

impl Drop for Mounted {
    fn drop(&mut self) {
        self.canvas.remove();
    }
}

async fn mount(view: Tabs) -> Mounted {
    let canvas: HtmlCanvasElement = document()
        .create_element("canvas")
        .unwrap()
        .dyn_into()
        .unwrap();
    canvas
        .style()
        .set_css_text("position:fixed;top:0;left:0;width:600px;height:600px");
    document().body().unwrap().append_child(&canvas).unwrap();
    let app = Mikui::new().child(view);
    let tabs = app.tree().get(app.tree().root()).unwrap().children[0];
    let handle = mikui_web::canvas::mount(
        canvas.clone(),
        app,
        WgpuRendererRegistry::with_defaults(),
        WgpuTheme::default(),
        Box::new(mikui_text::BitmapTextSystem::new()),
        None,
        None,
        None,
    )
    .await
    .unwrap();
    Mounted {
        canvas,
        handle,
        tabs,
    }
}

fn three() -> Tabs {
    Tabs::new()
        .tab("Alpha", Text::new("first"))
        .tab("Beta", Text::new("second"))
        .tab("Gamma", Text::new("third"))
}

impl Mounted {
    fn read(&self) -> TabsReading {
        self.handle
            .inspect(|tree, _| tabs::read(tree, self.tabs))
            .unwrap()
    }

    fn focused(&self) -> Option<NodeId> {
        self.handle.debug_focus().0
    }

    fn key(&self, key: &str) {
        let init = web_sys::KeyboardEventInit::new();
        init.set_key(key);
        init.set_code(if key == " " { "Space" } else { key });
        init.set_cancelable(true);
        init.set_bubbles(true);
        for kind in ["keydown", "keyup"] {
            let event =
                web_sys::KeyboardEvent::new_with_keyboard_event_init_dict(kind, &init).unwrap();
            self.canvas.dispatch_event(&event).unwrap();
        }
    }

    fn press(&self, at: usize) {
        let trigger = self.read().triggers[at];
        let rect = self
            .handle
            .inspect(|_, layouts| layouts.iter().find(|l| l.node == trigger).map(|l| l.rect))
            .expect("the trigger is laid out");
        let bounds = self.canvas.get_bounding_client_rect();
        let init = web_sys::PointerEventInit::new();
        init.set_pointer_id(1);
        init.set_pointer_type("mouse");
        init.set_is_primary(true);
        init.set_button(0);
        init.set_bubbles(true);
        init.set_cancelable(true);
        init.set_client_x((bounds.left() + f64::from(rect.center().x)) as i32);
        init.set_client_y((bounds.top() + f64::from(rect.center().y)) as i32);
        for (kind, buttons) in [("pointerdown", 1), ("pointerup", 0)] {
            init.set_buttons(buttons);
            let event = web_sys::PointerEvent::new_with_event_init_dict(kind, &init).unwrap();
            self.canvas.dispatch_event(&event).unwrap();
        }
    }
}

#[wasm_bindgen_test]
async fn a_press_selects_a_tab_and_focuses_it() {
    let w = mount(three()).await;
    w.press(2);
    assert_eq!(w.read().selected, Some(2));
    assert_eq!(w.focused(), Some(w.read().triggers[2]));
}

#[wasm_bindgen_test]
async fn a_disabled_tab_or_group_takes_no_press() {
    for view in [
        three().disabled(true),
        Tabs::new()
            .tab("Alpha", Text::new("first"))
            .item(TabItem::new("Beta").disabled(true)),
    ] {
        let w = mount(view).await;
        w.press(1);
        assert_eq!(w.read().selected, Some(0));
    }
    let w = mount(three().disabled(true)).await;
    w.press(1);
    assert_eq!(w.focused(), None);
}

#[wasm_bindgen_test]
async fn home_and_end_move_the_focus_and_enter_or_space_selects() {
    let w = mount(three()).await;
    let triggers = w.read().triggers;
    w.key("Tab");
    assert_eq!(w.focused(), Some(triggers[0]));
    for (key, at, selected) in [("End", 2, 0), ("Enter", 2, 2), ("Home", 0, 2), (" ", 0, 0)] {
        w.key(key);
        assert_eq!(w.focused(), Some(triggers[at]), "{key:?}");
        assert_eq!(w.read().selected, Some(selected), "{key:?}");
    }
}

#[wasm_bindgen_test]
async fn left_and_right_move_the_focus_in_a_vertical_list_too() {
    let w = mount(three().orientation(TabsOrientation::Vertical)).await;
    let triggers = w.read().triggers;
    w.key("Tab");
    for (key, at) in [("ArrowRight", 1), ("ArrowLeft", 0)] {
        w.key(key);
        assert_eq!(w.focused(), Some(triggers[at]), "{key}");
        assert_eq!(w.read().selected, Some(0), "{key}");
    }
}
