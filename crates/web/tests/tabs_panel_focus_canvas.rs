#![cfg(all(target_arch = "wasm32", feature = "webgpu"))]
//! The shown panel of `Tabs` as a stop of the Tab key in the canvas.
mod canvas_mount;

use std::cell::Cell;
use std::rc::Rc;

use mikui_core::components::tabs::{self, TabsReading};
use mikui_core::components::{
    alert_dialog, dialog, Button, Dialog, Mikui, Tabs, Text, TextField, View,
};
use mikui_runtime::{AppTree, NodeId, NodeKind};
use mikui_web::canvas::CanvasHandle;
use mikui_web::document;
use wasm_bindgen::JsCast;
use wasm_bindgen_test::*;
use web_sys::HtmlCanvasElement;

wasm_bindgen_test_configure!(run_in_browser);

fn two(pressed: &Rc<Cell<u32>>) -> Tabs {
    let count = Rc::clone(pressed);
    Tabs::new()
        .tab(
            "Alpha",
            View::new()
                .child(Text::new("first"))
                .child(TextField::new(""))
                .child(Button::new("Inner").on_press(move || count.set(count.get() + 1))),
        )
        .tab("Beta", Text::new("second"))
}

struct Mounted {
    canvas: HtmlCanvasElement,
    handle: CanvasHandle,
}

impl Drop for Mounted {
    fn drop(&mut self) {
        self.canvas.remove();
    }
}

async fn mount<T>(build: impl Fn() -> (Mikui, T)) -> (Mounted, T) {
    let canvas: HtmlCanvasElement = document()
        .create_element("canvas")
        .unwrap()
        .dyn_into()
        .unwrap();
    canvas
        .style()
        .set_css_text("position:fixed;top:0;left:0;width:600px;height:600px");
    document().body().unwrap().append_child(&canvas).unwrap();
    let (handle, known) = canvas_mount::mount(&canvas, build).await;
    (Mounted { canvas, handle }, known)
}

struct Window {
    mounted: Mounted,
    before: NodeId,
    after: NodeId,
    tabs: NodeId,
    field: NodeId,
    inner: NodeId,
    pressed: Rc<Cell<u32>>,
}

async fn window(disabled: bool) -> Window {
    let pressed = Rc::new(Cell::new(0));
    let build = || {
        let mut core = Mikui::new()
            .child(Button::new("Before").on_press(|| {}))
            .child(two(&pressed).disabled(disabled))
            .child(Button::new("After").on_press(|| {}));
        let tree = core.tree_mut();
        let top = tree.get(tree.root()).unwrap().children.clone();
        let panel = tabs::read(tree, top[1]).unwrap().panels[0].unwrap();
        let content = tree.get(panel).unwrap().children[0];
        let content = tree.get(content).unwrap().children.clone();
        (core, (top, content))
    };
    let (mounted, (top, content)) = mount(build).await;
    Window {
        mounted,
        before: top[0],
        tabs: top[1],
        after: top[2],
        field: content[1],
        inner: content[2],
        pressed,
    }
}

impl Mounted {
    /// Down and up. Returns whether the canvas kept the key from the page.
    fn key(&self, key: &str, shift: bool) -> bool {
        let init = web_sys::KeyboardEventInit::new();
        init.set_key(key);
        init.set_code(if key == " " { "Space" } else { key });
        init.set_shift_key(shift);
        init.set_cancelable(true);
        init.set_bubbles(true);
        let mut kept = false;
        for kind in ["keydown", "keyup"] {
            let event =
                web_sys::KeyboardEvent::new_with_keyboard_event_init_dict(kind, &init).unwrap();
            self.canvas.dispatch_event(&event).unwrap();
            kept |= event.default_prevented();
        }
        kept
    }

    fn focused(&self) -> Option<NodeId> {
        self.handle.debug_focus().0
    }

    fn tab(&self, shift: bool) -> Option<NodeId> {
        self.key("Tab", shift);
        self.focused()
    }
}

impl Window {
    fn read(&self) -> TabsReading {
        self.mounted
            .handle
            .inspect(|tree, _| tabs::read(tree, self.tabs))
            .unwrap()
    }

    fn panel(&self) -> NodeId {
        self.read().panels[0].unwrap()
    }

    fn to_panel(&self) {
        for _ in 0..3 {
            self.mounted.tab(false);
        }
        assert_eq!(self.mounted.focused(), Some(self.panel()));
    }

    fn edit(&self, change: impl FnOnce(&mut AppTree)) {
        self.mounted.handle.debug_edit_tree(change);
    }
}

const KEYS: [&str; 8] = [
    "ArrowLeft",
    "ArrowRight",
    "ArrowUp",
    "ArrowDown",
    "Home",
    "End",
    "Enter",
    " ",
];

#[wasm_bindgen_test]
async fn tab_goes_from_the_selected_tab_to_its_panel_and_on_into_it() {
    let w = window(false).await;
    let order = [
        w.before,
        w.read().triggers[0],
        w.panel(),
        w.field,
        w.inner,
        w.after,
    ];
    for expected in order {
        assert_eq!(w.mounted.tab(false), Some(expected));
    }
    for &expected in order.iter().rev().skip(1) {
        assert_eq!(w.mounted.tab(true), Some(expected));
    }
}

#[wasm_bindgen_test]
async fn keys_in_and_on_a_panel_do_not_move_the_tabs() {
    let w = window(false).await;
    w.to_panel();
    let kept = (Some(0), Some(0));
    for key in KEYS {
        assert!(!w.mounted.key(key, false), "{key:?} is left to the page");
        assert_eq!(w.mounted.focused(), Some(w.panel()), "{key:?}");
        assert_eq!((w.read().selected, w.read().tab_stop), kept, "{key:?}");
    }
    w.mounted.tab(false);
    assert_eq!(w.mounted.tab(false), Some(w.inner));
    for key in KEYS {
        w.mounted.key(key, false);
        assert_eq!(w.mounted.focused(), Some(w.inner), "{key:?}");
        assert_eq!((w.read().selected, w.read().tab_stop), kept, "{key:?}");
    }
    assert_eq!(w.pressed.get(), 2, "Enter and Space press the button");
}

#[wasm_bindgen_test]
async fn a_text_field_in_a_panel_takes_its_keys() {
    let w = window(false).await;
    w.to_panel();
    assert_eq!(w.mounted.tab(false), Some(w.field));
    w.mounted.key("a", false);
    w.mounted.key("b", false);
    let value = w
        .mounted
        .handle
        .inspect(|tree, _| match &tree.get(w.field).unwrap().kind {
            NodeKind::TextField(field) => field.value.clone(),
            _ => panic!("a text field"),
        });
    assert_eq!(value, "ab");
    assert_eq!(w.read().selected, Some(0));
}

#[wasm_bindgen_test]
async fn a_panel_that_is_hidden_or_removed_loses_the_focus() {
    for removed in [false, true] {
        let w = window(false).await;
        w.to_panel();
        let panel = w.panel();
        w.edit(|tree| {
            if removed {
                tree.remove_node(panel);
            } else {
                tabs::select(tree, w.tabs, 1);
            }
        });
        assert_eq!(w.mounted.focused(), None, "removed: {removed}");
    }
}

#[wasm_bindgen_test]
async fn a_disabled_group_keeps_its_panel_as_a_stop() {
    let w = window(true).await;
    assert_eq!(w.mounted.tab(false), Some(w.before));
    assert_eq!(w.mounted.tab(false), Some(w.panel()));
}

#[wasm_bindgen_test]
async fn a_press_on_a_panel_gives_it_no_focus() {
    let w = window(false).await;
    let panel = w.panel();
    let (x, y) = w.mounted.handle.inspect(|_, layouts| {
        let rect = layouts.iter().find(|l| l.node == panel).unwrap().rect;
        (rect.origin.x + 2., rect.origin.y + 2.)
    });
    let init = web_sys::PointerEventInit::new();
    init.set_pointer_id(1);
    init.set_pointer_type("mouse");
    init.set_client_x(x as i32);
    init.set_client_y(y as i32);
    init.set_button(0);
    init.set_cancelable(true);
    for kind in ["pointerdown", "pointerup"] {
        let event = web_sys::PointerEvent::new_with_event_init_dict(kind, &init).unwrap();
        w.mounted.canvas.dispatch_event(&event).unwrap();
    }
    assert_eq!(w.mounted.focused(), None);
}

#[wasm_bindgen_test]
async fn a_panel_in_a_dialog_is_a_stop() {
    let pressed = Rc::default();
    let build = || {
        let mut core = Mikui::new().child(Dialog::new("Open", "Title").child(two(&pressed)));
        let tree = core.tree_mut();
        let mut pending = vec![tree.root()];
        let mut found = (None, None, None);
        while let Some(id) = pending.pop() {
            if let Some(reading) = tabs::read(tree, id) {
                found.0 = reading.panels[0];
                found.2 = Some(reading.triggers[0]);
            }
            if dialog::is_dialog(tree, id) {
                found.1 = Some(id);
            }
            pending.extend(tree.get(id).unwrap().children.iter());
        }
        let (Some(panel), Some(trigger), Some(tab)) = found else {
            panic!("tabs in a dialog");
        };
        assert!(alert_dialog::open_alert_dialog(tree, trigger));
        (core, (panel, tab))
    };
    let (mounted, (panel, tab)) = mount(build).await;
    let stops: Vec<_> = (0..8).map(|_| mounted.tab(false)).collect();
    let at = stops.iter().position(|&stop| stop == Some(panel));
    assert_eq!(at.map(|at| stops[at - 1]), Some(Some(tab)), "{stops:?}");
}
