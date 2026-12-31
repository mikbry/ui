//! The shown panel of `Tabs` as a stop of the Tab key in a native window.

use std::cell::Cell;
use std::rc::Rc;

use super::WgpuApp;
use crate::platform::KeyCode;
use crate::WgpuRendererRegistry;
use mikui_core::components::tabs::{self, TabsReading};
use mikui_core::components::{
    alert_dialog, dialog, Button, Dialog, Mikui, Tabs, Text, TextField, View,
};
use mikui_runtime::{NodeId, NodeKind};

struct Window {
    app: WgpuApp,
    before: NodeId,
    after: NodeId,
    tabs: NodeId,
    field: NodeId,
    inner: NodeId,
    pressed: Rc<Cell<u32>>,
}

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

pub(super) fn open(core: Mikui) -> WgpuApp {
    let mut app = WgpuApp::with_app_tree(core, WgpuRendererRegistry::with_defaults());
    app.set_surface_size(600, 600, 1.0);
    app.rebuild_scene_from_tree();
    app
}

fn window(disabled: bool) -> Window {
    let pressed = Rc::new(Cell::new(0));
    let mut core = Mikui::new()
        .child(Button::new("Before").on_press(|| {}))
        .child(two(&pressed).disabled(disabled))
        .child(Button::new("After").on_press(|| {}));
    let tree = core.tree_mut();
    let top = tree.get(tree.root()).unwrap().children.clone();
    let reading = tabs::read(tree, top[1]).unwrap();
    let panel = reading.panels[0].unwrap();
    let content = tree.get(panel).unwrap().children[0];
    let content = tree.get(content).unwrap().children.clone();
    Window {
        app: open(core),
        before: top[0],
        tabs: top[1],
        after: top[2],
        field: content[1],
        inner: content[2],
        pressed,
    }
}

/// What the window of this build does with a key, down and up.
#[cfg(winit_shell)]
pub(super) fn key(app: &mut WgpuApp, code: KeyCode, shift: bool) {
    app.note_focus_input(None);
    app.shift_held = shift;
    if code == KeyCode::Tab {
        app.apply_tab_press(shift);
    } else {
        let logical = match code {
            KeyCode::Enter => "Enter",
            KeyCode::Space => " ",
            _ => "",
        };
        let activated = app.handle_activation_key(code.into(), logical, true, false);
        app.handle_activation_key(code.into(), logical, false, false);
        if !activated && !app.apply_focused_view_input_key(code.into(), false) {
            app.apply_custom_control_key_down(code.into(), false);
        }
    }
    app.shift_held = false;
    app.rebuild_scene_from_tree();
}

#[cfg(not(winit_shell))]
pub(super) fn key(app: &mut WgpuApp, code: KeyCode, shift: bool) {
    app.appkit_key(code.into(), true, false, shift);
    app.appkit_key(code.into(), false, false, shift);
    app.rebuild_scene_from_tree();
}

impl Window {
    fn read(&self) -> TabsReading {
        tabs::read(self.app.core().unwrap().borrow().tree(), self.tabs).unwrap()
    }

    fn panel(&self) -> NodeId {
        self.read().panels[0].unwrap()
    }

    fn focused(&self) -> Option<NodeId> {
        self.app.focused_node()
    }

    fn tab(&mut self, shift: bool) -> Option<NodeId> {
        key(&mut self.app, KeyCode::Tab, shift);
        self.focused()
    }

    fn walk_to_panel(&mut self) {
        for _ in 0..3 {
            self.tab(false);
        }
        assert_eq!(self.focused(), Some(self.panel()));
    }

    fn value(&self) -> String {
        match &self
            .app
            .core()
            .unwrap()
            .borrow()
            .tree()
            .get(self.field)
            .unwrap()
            .kind
        {
            NodeKind::TextField(field) => field.value.clone(),
            _ => panic!("a text field"),
        }
    }
}

const KEYS: [KeyCode; 8] = [
    KeyCode::ArrowLeft,
    KeyCode::ArrowRight,
    KeyCode::ArrowUp,
    KeyCode::ArrowDown,
    KeyCode::Home,
    KeyCode::End,
    KeyCode::Enter,
    KeyCode::Space,
];

#[test]
fn tab_goes_from_the_selected_tab_to_its_panel_and_on_into_it() {
    let mut w = window(false);
    let order = [
        w.before,
        w.read().triggers[0],
        w.panel(),
        w.field,
        w.inner,
        w.after,
    ];
    for expected in order {
        assert_eq!(w.tab(false), Some(expected));
    }
    for &expected in order.iter().rev().skip(1) {
        assert_eq!(w.tab(true), Some(expected));
    }
}

#[test]
fn keys_in_and_on_a_panel_do_not_move_the_tabs() {
    let mut w = window(false);
    w.walk_to_panel();
    let kept = (Some(0), Some(0));
    for code in KEYS {
        key(&mut w.app, code, false);
        assert_eq!(w.focused(), Some(w.panel()), "{code:?}");
        assert_eq!((w.read().selected, w.read().tab_stop), kept, "{code:?}");
    }
    w.tab(false);
    w.tab(false);
    assert_eq!(w.focused(), Some(w.inner));
    for code in KEYS {
        key(&mut w.app, code, false);
        assert_eq!(w.focused(), Some(w.inner), "{code:?}");
        assert_eq!((w.read().selected, w.read().tab_stop), kept, "{code:?}");
    }
    assert_eq!(w.pressed.get(), 2, "Enter and Space press the button");
}

#[test]
fn a_text_field_in_a_panel_takes_its_keys() {
    let mut w = window(false);
    w.walk_to_panel();
    assert_eq!(w.tab(false), Some(w.field));
    for letter in ["a", "b"] {
        let code = KeyCode::KeyA.into();
        assert!(w
            .app
            .apply_focused_text_field_logical_key(code, None, Some(letter)));
    }
    assert_eq!(w.value(), "ab");
    assert_eq!(w.read().selected, Some(0));
}

#[test]
fn a_panel_that_is_hidden_or_removed_loses_the_focus() {
    for removed in [false, true] {
        let mut w = window(false);
        w.walk_to_panel();
        let panel = w.panel();
        {
            let mut core = w.app.core().unwrap().borrow_mut();
            if removed {
                core.tree_mut().remove_node(panel);
            } else {
                tabs::select(core.tree_mut(), w.tabs, 1);
            }
        }
        w.app.rebuild_scene_from_tree();
        assert_eq!(w.focused(), None, "removed: {removed}");
    }
}

#[test]
fn a_disabled_group_keeps_its_panel_as_a_stop() {
    let mut w = window(true);
    assert_eq!(w.tab(false), Some(w.before));
    assert_eq!(w.tab(false), Some(w.panel()));
}

#[test]
fn a_panel_gets_no_hit_target_and_a_press_on_it_no_focus() {
    let mut w = window(false);
    let panel = w.panel();
    assert!(w.app.hit_tests.iter().all(|hit| hit.node != panel));
    w.app.sync_focused_node_on_click(Some(panel));
    assert_eq!(w.focused(), None);
}

#[test]
fn a_panel_in_a_dialog_is_a_stop() {
    let pressed = Rc::default();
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
    let mut app = open(core);
    let stops: Vec<_> = (0..8)
        .map(|_| {
            key(&mut app, KeyCode::Tab, false);
            app.focused_node()
        })
        .collect();
    let at = stops.iter().position(|&stop| stop == Some(panel));
    assert_eq!(at.map(|at| stops[at - 1]), Some(Some(tab)), "{stops:?}");
}
