#![cfg(all(target_arch = "wasm32", feature = "webgpu"))]
//! A press on a blank place in the canvas, and a right press on a tab.
mod canvas_mount;

use mikui_core::components::slider;
use mikui_core::components::tabs::{self, TabsReading};
use mikui_core::components::{Button, Mikui, Slider, TabItem, Tabs, Text, TextField};
use mikui_runtime::NodeId;
use mikui_web::canvas::CanvasHandle;
use mikui_web::document;
use std::cell::Cell;
use std::rc::Rc;
use wasm_bindgen::{prelude::wasm_bindgen, JsCast};
use wasm_bindgen_test::*;
use web_sys::HtmlCanvasElement;

wasm_bindgen_test_configure!(run_in_browser);

#[wasm_bindgen(inline_js = "export function refuseAdapters(times) {
    const gpu = navigator.gpu;
    gpu.requestAdapter = function (...options) {
        if (times-- > 0) return Promise.resolve(null);
        delete gpu.requestAdapter;
        return gpu.requestAdapter(...options);
    };
}")]
extern "C" {
    /// The browser gives no adapter to the next `times` that ask.
    #[wasm_bindgen(js_name = refuseAdapters)]
    fn refuse_adapters(times: u32);
}

struct Mounted {
    canvas: HtmlCanvasElement,
    handle: CanvasHandle,
    /// Before, the Slider, the text field, the Tabs and After.
    top: Vec<NodeId>,
    tabs: NodeId,
    changes: Rc<Cell<u32>>,
}

impl Drop for Mounted {
    fn drop(&mut self) {
        self.canvas.remove();
    }
}

async fn mount(activate: bool) -> Mounted {
    mount_page(activate, None).await
}

/// With `edge`, only the Tabs and one button: the Tabs first or last.
async fn mount_page(activate: bool, edge: Option<bool>) -> Mounted {
    let canvas: HtmlCanvasElement = document()
        .create_element("canvas")
        .unwrap()
        .dyn_into()
        .unwrap();
    canvas
        .style()
        .set_css_text("position:fixed;top:0;left:0;width:600px;height:600px");
    document().body().unwrap().append_child(&canvas).unwrap();
    let changes = Rc::new(Cell::new(0));
    let count = Rc::clone(&changes);
    let tabs = || {
        let count = Rc::clone(&count);
        Tabs::new()
            .tab("Alpha", Text::new("first"))
            .tab("Beta", Text::new("second"))
            .item(TabItem::new("Gamma").disabled(true))
            .activate_on_focus(activate)
            .on_change(move |_| count.set(count.get() + 1))
    };
    let button = |label| Button::new(label).on_press(|| {});
    let build = || {
        let app = match edge {
            None => Mikui::new()
                .child(button("Before"))
                .child(Slider::new())
                .child(TextField::new(""))
                .child(tabs())
                .child(button("After")),
            Some(true) => Mikui::new().child(tabs()).child(button("After")),
            Some(false) => Mikui::new().child(button("Before")).child(tabs()),
        };
        let top = app.tree().get(app.tree().root()).unwrap().children.clone();
        (app, top)
    };
    let (handle, top) = canvas_mount::mount(&canvas, build).await;
    Mounted {
        canvas,
        handle,
        tabs: top[match edge {
            None => 3,
            Some(true) => 0,
            Some(false) => 1,
        }],
        top,
        changes,
    }
}

/// No part of the page is here.
const OUTSIDE: (f32, f32) = (590., 590.);

impl Mounted {
    fn read(&self) -> TabsReading {
        self.handle
            .inspect(|tree, _| tabs::read(tree, self.tabs))
            .unwrap()
    }

    fn focused(&self) -> Option<NodeId> {
        self.handle.debug_focus().0
    }

    fn center(&self, id: NodeId) -> (f32, f32) {
        let rect = self
            .handle
            .inspect(|_, layouts| layouts.iter().find(|l| l.node == id).map(|l| l.rect))
            .expect("laid out");
        (rect.center().x, rect.center().y)
    }

    /// The padding of the list, above the first tab.
    fn padding(&self) -> (f32, f32) {
        let trigger = self.read().triggers[0];
        let rect = self
            .handle
            .inspect(|tree, layouts| {
                let list = tree.get(trigger)?.parent?;
                layouts.iter().find(|l| l.node == list).map(|l| l.rect)
            })
            .expect("the list is laid out");
        (rect.center().x, rect.origin.y + 1.)
    }

    fn pointer(&self, kind: &str, at: (f32, f32), device: &str, button: i16) {
        let bounds = self.canvas.get_bounding_client_rect();
        let init = web_sys::PointerEventInit::new();
        init.set_pointer_id(1);
        init.set_pointer_type(device);
        init.set_is_primary(true);
        init.set_button(button);
        init.set_buttons(match (kind, button) {
            ("pointerup", _) => 0,
            (_, 2) => 2,
            _ => 1,
        });
        init.set_bubbles(true);
        init.set_cancelable(true);
        init.set_client_x((bounds.left() + f64::from(at.0)) as i32);
        init.set_client_y((bounds.top() + f64::from(at.1)) as i32);
        let event = web_sys::PointerEvent::new_with_event_init_dict(kind, &init).unwrap();
        self.canvas.dispatch_event(&event).unwrap();
    }

    fn down(&self, at: (f32, f32)) {
        self.pointer("pointerdown", at, "mouse", 0);
    }

    fn up(&self, at: (f32, f32)) {
        self.pointer("pointerup", at, "mouse", 0);
    }

    fn click(&self, at: (f32, f32)) {
        self.down(at);
        self.up(at);
    }

    fn tab(&self, shift: bool) -> Option<NodeId> {
        self.tab_key(shift);
        self.focused()
    }

    /// Whether the canvas kept the key from the browser.
    fn tab_key(&self, shift: bool) -> bool {
        let init = web_sys::KeyboardEventInit::new();
        init.set_key("Tab");
        init.set_code("Tab");
        init.set_shift_key(shift);
        init.set_cancelable(true);
        init.set_bubbles(true);
        let event =
            web_sys::KeyboardEvent::new_with_keyboard_event_init_dict("keydown", &init).unwrap();
        self.canvas.dispatch_event(&event).unwrap();
        event.default_prevented()
    }
}

#[wasm_bindgen_test]
async fn other_controls_keep_the_focus_until_the_release() {
    for padding in [false, true] {
        for stops in 1..=3 {
            let w = mount(false).await;
            for _ in 0..stops {
                w.tab(false);
            }
            let held = w.focused().unwrap();
            match stops {
                1 => assert_eq!(held, w.top[0]),
                2 => assert!(w
                    .handle
                    .inspect(|tree, _| slider::thumb(tree, held).is_some())),
                _ => assert_eq!(held, w.top[2]),
            }
            let at = if padding { w.padding() } else { OUTSIDE };
            w.down(at);
            assert_eq!(w.focused(), Some(held), "{stops} {padding}");
            w.up(at);
            assert_eq!(w.focused(), None, "{stops} {padding}");
        }
    }
}

#[wasm_bindgen_test]
async fn a_tab_or_a_panel_loses_the_focus_on_the_way_down_of_a_mouse() {
    let w = mount(false).await;
    let trigger = w.read().triggers[1];
    w.click(w.center(trigger));
    assert_eq!(w.focused(), Some(trigger));
    // A finger may only be scrolling.
    w.pointer("pointerdown", OUTSIDE, "touch", 0);
    assert_eq!(w.focused(), Some(trigger));
    w.pointer("pointerup", OUTSIDE, "touch", 0);
    assert_eq!(w.focused(), None);

    w.click(w.center(trigger));
    w.down(OUTSIDE);
    assert_eq!(w.focused(), None);
    w.up(OUTSIDE);

    let panel = w.read().panels[1].unwrap();
    w.click(w.center(trigger));
    assert_eq!(w.tab(false), Some(panel));
    w.down(w.padding());
    assert_eq!(w.focused(), None);
}

#[wasm_bindgen_test]
async fn tab_goes_on_from_a_blank_press_in_the_tabs() {
    let w = mount(false).await;
    let read = w.read();
    let (first, second) = (read.triggers[0], read.panels[0].unwrap());
    for (reverse, wanted) in [(false, first), (true, w.top[2])] {
        w.click(w.center(first));
        w.click(w.padding());
        assert_eq!(w.tab(reverse), Some(wanted), "{reverse}");
    }
    // A disabled tab takes no focus, and Tab goes on from its list.
    w.click(w.center(read.triggers[2]));
    assert_eq!(w.focused(), None);
    assert_eq!(w.tab(false), Some(first));
    // From the panel, past the panel itself.
    w.click(w.center(first));
    w.click(w.center(second));
    assert_eq!(w.tab(false), Some(w.top[4]));
    // Outside the Tabs, nothing is remembered.
    w.click(w.center(first));
    w.click(OUTSIDE);
    assert_eq!(w.tab(false), Some(w.top[0]));
}

#[wasm_bindgen_test]
async fn a_right_press_on_a_tab_moves_the_focus_and_the_stop_and_selects_nothing() {
    let w = mount(true).await;
    let trigger = w.read().triggers[1];
    let at = w.center(trigger);
    w.pointer("pointerdown", at, "mouse", 2);
    w.pointer("pointerup", at, "mouse", 2);
    assert_eq!(w.focused(), Some(trigger));
    let read = w.read();
    assert_eq!((read.selected, read.tab_stop), (Some(0), Some(1)));
    assert_eq!(w.changes.get(), 0);
}

#[wasm_bindgen_test]
async fn a_right_press_on_a_disabled_tab_does_what_a_left_press_does() {
    let mut did = Vec::new();
    for button in [0, 2] {
        let w = mount(true).await;
        let read = w.read();
        w.click(w.center(read.triggers[0]));
        let at = w.center(read.triggers[2]);
        w.pointer("pointerdown", at, "mouse", button);
        w.pointer("pointerup", at, "mouse", button);
        let read = w.read();
        let focused = read.triggers.iter().position(|&id| Some(id) == w.focused());
        did.push((focused, read.selected, read.tab_stop, w.changes.get()));
    }
    assert_eq!(did[0], did[1]);
}

#[wasm_bindgen_test]
async fn tab_leaves_the_canvas_from_a_blank_press_at_its_edge() {
    for reverse in [false, true] {
        let w = mount_page(false, Some(reverse)).await;
        let trigger = w.read().triggers[0];
        w.click(w.center(trigger));
        // Past the panel forwards, before the list backwards.
        let at = if reverse {
            w.padding()
        } else {
            w.center(w.read().panels[0].unwrap())
        };
        w.click(at);
        assert!(!w.tab_key(reverse), "{reverse}");
        assert_eq!(w.focused(), None, "{reverse}");
    }
}

#[wasm_bindgen_test]
async fn a_canvas_is_mounted_after_the_browser_gave_no_adapter() {
    refuse_adapters(2);
    let w = mount(false).await;
    w.click(w.center(w.read().triggers[0]));
    assert_eq!(w.focused(), Some(w.read().triggers[0]));
}
