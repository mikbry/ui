#![cfg(all(target_arch = "wasm32", feature = "webgpu"))]
//! Presses and keys on the tabs of `Tabs` in the canvas.
mod canvas_mount;

use mikui_core::components::tabs::{self, TabsReading};
use mikui_core::components::{Component, Dialog, Mikui, TabItem, Tabs, TabsOrientation, Text};
use mikui_runtime::{NodeId, NodeKind};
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

/// `view` holds one `Tabs`, or is one.
async fn mount<C: Component + 'static>(view: impl Fn() -> C) -> Mounted {
    let canvas: HtmlCanvasElement = document()
        .create_element("canvas")
        .unwrap()
        .dyn_into()
        .unwrap();
    canvas
        .style()
        .set_css_text("position:fixed;top:0;left:0;width:600px;height:600px");
    document().body().unwrap().append_child(&canvas).unwrap();
    let build = || {
        let app = Mikui::new().child(view());
        let tree = app.tree();
        let tabs = tree
            .nodes()
            .find(|node| tabs::part(tree, node.id) == Some(tabs::TabsPart::Root))
            .expect("a Tabs")
            .id;
        (app, tabs)
    };
    let (handle, tabs) = canvas_mount::mount(&canvas, build).await;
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
    let w = mount(three).await;
    w.press(2);
    assert_eq!(w.read().selected, Some(2));
    assert_eq!(w.focused(), Some(w.read().triggers[2]));
}

#[wasm_bindgen_test]
async fn a_disabled_tab_or_group_takes_no_press() {
    let one: fn() -> Tabs = || {
        Tabs::new()
            .tab("Alpha", Text::new("first"))
            .item(TabItem::new("Beta").disabled(true))
    };
    for view in [|| three().disabled(true), one] {
        let w = mount(view).await;
        w.press(1);
        assert_eq!(w.read().selected, Some(0));
    }
    let w = mount(|| three().disabled(true)).await;
    w.press(1);
    assert_eq!(w.focused(), None);
}

#[wasm_bindgen_test]
async fn home_and_end_move_the_focus_and_enter_or_space_selects() {
    let w = mount(three).await;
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
    let w = mount(|| three().orientation(TabsOrientation::Vertical)).await;
    let triggers = w.read().triggers;
    w.key("Tab");
    for (key, at) in [("ArrowRight", 1), ("ArrowLeft", 0)] {
        w.key(key);
        assert_eq!(w.focused(), Some(triggers[at]), "{key}");
        assert_eq!(w.read().selected, Some(0), "{key}");
    }
}

#[wasm_bindgen_test]
async fn keys_reach_the_tabs_of_an_open_dialog() {
    let w = mount(|| Dialog::new("Edit", "Title").child(three())).await;
    let triggers = w.read().triggers;
    w.key("Tab");
    w.key("Enter");
    let open = || {
        w.handle.inspect(|tree, _| {
            tree.nodes().any(|node| {
                matches!(&node.kind, NodeKind::Custom { type_name, props }
                    if type_name == "alert_dialog_trigger" && props["open"] == true)
            })
        })
    };
    assert!(open());
    for _ in 0..4 {
        if w.focused() == Some(triggers[0]) {
            break;
        }
        w.key("Tab");
    }
    assert_eq!(w.focused(), Some(triggers[0]));
    for (key, at, selected) in [
        ("ArrowRight", 1, 0),
        ("Enter", 1, 1),
        ("End", 2, 1),
        (" ", 2, 2),
        ("ArrowLeft", 1, 2),
        ("Home", 0, 2),
    ] {
        w.key(key);
        assert_eq!(w.focused(), Some(triggers[at]), "{key:?}");
        assert_eq!(w.read().selected, Some(selected), "{key:?}");
    }
    assert!(open(), "the keys leave the dialog open");
    let inside: Vec<_> = (0..6)
        .map(|_| {
            w.key("Tab");
            w.focused()
        })
        .collect();
    assert!(inside.contains(&Some(triggers[0])), "{inside:?}");
    for _ in 0..6 {
        if w.focused() == Some(triggers[0]) {
            break;
        }
        w.key("Tab");
    }
    assert_eq!(w.focused(), Some(triggers[0]));
    w.key("Escape");
    assert!(!open(), "Escape closes it from a tab");
}
