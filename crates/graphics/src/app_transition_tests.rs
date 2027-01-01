//! Transitions in a window, on a clock the test sets.

use std::{cell::Cell, rc::Rc, time::Duration, time::Instant};

use mikui_core::components::select::{Select, SelectOption};
use mikui_core::components::{Mikui, Toggle, View};
use mikui_runtime::animation::set_reduced_motion;
use mikui_runtime::{NodeId, NodeKind};

use super::*;
use crate::platform::{KeyCode, PhysicalKey};
use crate::scene::Primitive;
use crate::transitions::tests::preference;
use crate::types::{Point, Size};
use crate::WgpuRendererRegistry;

struct Page {
    app: WgpuApp,
    time: Rc<Cell<u64>>,
    node: NodeId,
}

fn page(core: Mikui, node: impl Fn(&mikui_runtime::AppTree) -> NodeId) -> Page {
    let id = node(core.tree());
    let mut app = WgpuApp::with_app_tree(core, WgpuRendererRegistry::with_defaults());
    let time = Rc::new(Cell::new(0));
    let (start, read) = (Instant::now(), time.clone());
    app.clock = Clock(Some(Rc::new(move || {
        start + Duration::from_millis(read.get())
    })));
    app.resize_scene_viewport(Size::new(600., 500.));
    Page {
        app,
        time,
        node: id,
    }
}

fn of_type<'a>(name: &'a str) -> impl Fn(&mikui_runtime::AppTree) -> NodeId + 'a {
    move |tree| {
        tree.nodes()
            .find(|node| matches!(&node.kind, NodeKind::Custom { type_name, .. } if type_name == name))
            .unwrap()
            .id
    }
}

fn switch(checked: bool) -> Page {
    page(
        Mikui::new().child(View::new().child(Toggle::new().label("Power").checked(checked))),
        of_type("toggle"),
    )
}

impl Page {
    /// What the window shows at `millis`.
    fn at(&mut self, millis: u64) -> Vec<Primitive> {
        self.time.set(millis);
        self.app.update_frame();
        self.app.scene.primitives.clone()
    }

    fn set(&mut self, prop: &str, value: bool) {
        let mut core = self.app.core.as_ref().unwrap().borrow_mut();
        let NodeKind::Custom { props, .. } = &mut core.tree_mut().get_mut(self.node).unwrap().kind
        else {
            panic!("not a component")
        };
        props[prop] = serde_json::json!(value);
        core.tree_mut().mark_dirty();
    }

    fn checked(&self) -> bool {
        let core = self.app.core.as_ref().unwrap().borrow();
        let NodeKind::Custom { props, .. } = &core.tree().get(self.node).unwrap().kind else {
            panic!("not a Switch")
        };
        props["checked"].as_bool().unwrap()
    }

    fn center(&self) -> Point {
        self.app
            .layouts
            .iter()
            .find(|frame| frame.node == self.node)
            .expect("laid out")
            .rect
            .center()
    }

    fn click(&mut self, at: Point) {
        self.app.handle_mouse_press(at, self.app.clock.now());
        self.app.handle_mouse_release(at);
    }

    fn idle(&self) -> bool {
        self.app.animations.deadline().is_none()
    }
}

/// A Switch that was never anything but `checked`.
fn settled(checked: bool) -> Vec<Primitive> {
    switch(checked).at(0)
}

#[test]
fn the_first_frame_is_still() {
    let _lock = preference();
    let mut page = switch(true);
    let first = page.at(0);
    assert!(page.idle());
    assert_eq!(first, page.at(75));
}

#[test]
fn a_change_from_code_moves_and_then_no_frame_is_asked_for() {
    let _lock = preference();
    let mut page = switch(false);
    let off = page.at(0);
    page.set("checked", true);
    let start = page.at(1000);
    assert!(page.checked() && !page.idle());
    let middle = page.at(1075);
    let end = page.at(1150);
    assert!(page.idle());
    assert_ne!(start, middle);
    assert_ne!(middle, end);
    assert_ne!(off, end);
    assert_eq!(end, settled(true));
    assert_eq!(end, page.at(2000));
}

#[test]
fn a_key_and_the_pointer_move_it_as_code_does() {
    let _lock = preference();
    for way in ["key", "pointer"] {
        let mut page = switch(false);
        page.at(0);
        if way == "key" {
            assert!(page.app.apply_tab_press(false));
            page.at(500);
            page.at(800);
            let space = PhysicalKey::Code(KeyCode::Space);
            assert!(page.app.handle_activation_key(space, " ", true, false));
            assert!(page.app.handle_activation_key(space, " ", false, false));
        } else {
            let at = page.center();
            page.click(at);
        }
        assert!(page.checked(), "{way}");
        let start = page.at(1000);
        let middle = page.at(1075);
        let end = page.at(1150);
        assert!(page.idle(), "{way}");
        assert_ne!(start, middle, "{way}");
        assert_ne!(middle, end, "{way}");
    }
}

#[test]
fn a_disabled_switch_fades() {
    let _lock = preference();
    let mut page = switch(false);
    let enabled = page.at(0);
    page.set("disabled", true);
    page.at(1000);
    let middle = page.at(1075);
    let end = page.at(1150);
    assert!(page.idle());
    assert_ne!(enabled, middle);
    assert_ne!(middle, end);
}

#[test]
fn a_return_in_the_middle_starts_from_what_is_shown_and_is_shorter() {
    let _lock = preference();
    let mut page = switch(false);
    page.at(0);
    page.set("checked", true);
    page.at(1000);
    let turned = page.at(1060);
    page.set("checked", false);
    assert_eq!(page.at(1060), turned);
    // The whole duration back would end at 1210.
    page.at(1140);
    assert!(!page.idle());
    let end = page.at(1160);
    assert!(page.idle());
    assert_eq!(end, settled(false));
}

#[test]
fn reduced_motion_shows_the_end_also_in_the_middle() {
    let _lock = preference();
    let mut page = switch(false);
    page.at(0);
    page.set("checked", true);
    page.at(1000);
    page.at(1060);
    set_reduced_motion(true);
    let shown = page.at(1061);
    let idle = page.idle();
    page.set("checked", false);
    let back = page.at(1070);
    set_reduced_motion(false);
    assert!(idle && page.idle());
    assert_eq!(shown, settled(true));
    assert_eq!(back, settled(false));
}

fn fruit(dialog: bool) -> Page {
    let select = Select::new()
        .aria_label("Fruit")
        .placeholder("Pick a fruit")
        .align_item_with_trigger(false)
        .item(SelectOption::new("apple", "Apple"))
        .item(SelectOption::new("banana", "Banana"));
    let core = if dialog {
        Mikui::new().child(mikui_core::components::Dialog::new("Open", "Fruit").child(select))
    } else {
        Mikui::new().child(View::new().class("w-96 p-8").child(select))
    };
    page(core, of_type("select"))
}

fn open_dialog(page: &mut Page) {
    let trigger = of_type("alert_dialog_trigger")(page.app.core.as_ref().unwrap().borrow().tree());
    let select = std::mem::replace(&mut page.node, trigger);
    page.at(0);
    let at = page.center();
    page.click(at);
    page.node = select;
}

#[test]
fn a_closing_list_takes_no_input_and_is_gone_afterwards() {
    let _lock = preference();
    for dialog in [false, true] {
        let mut page = fruit(dialog);
        if dialog {
            open_dialog(&mut page);
        }
        page.at(500);
        let trigger = page.center();
        page.time.set(1000);
        page.click(trigger);
        assert!(page.app.open_list().is_some());
        page.at(1000);
        let opening = page.at(1050);
        let open = page.at(1200);
        assert_ne!(opening, open, "{dialog}");
        let item = {
            let core = page.app.core.as_ref().unwrap().borrow();
            mikui_core::components::select::list_items(core.tree(), page.node)[1].0
        };
        let trigger_node = std::mem::replace(&mut page.node, item);
        let over_item = page.center();

        page.time.set(2000);
        assert!(page.app.apply_escape_press());
        assert!(page.app.open_list().is_none());
        page.at(2000);
        let closing = page.at(2050);
        assert!(!page.idle(), "{dialog}");
        assert!(page.app.layouts.iter().all(|frame| frame.node != item));
        assert!(page.app.hit_tests.iter().all(|hit| hit.node != item));
        let gone = page.at(2150);
        assert!(closing.len() > gone.len(), "{dialog}");
        assert!(page.idle(), "{dialog}");
        assert_eq!(gone, page.at(3000));
        page.click(over_item);
        assert!(page.app.open_list().is_none());

        // Opening again while it closes starts the entrance again.
        page.node = trigger_node;
        page.time.set(4000);
        page.click(trigger);
        page.at(4000);
        page.at(4200);
        page.time.set(5000);
        assert!(page.app.apply_escape_press());
        page.at(5000);
        page.at(5040);
        page.click(trigger);
        assert!(page.app.open_list().is_some(), "{dialog}");
        let start = page.at(5040);
        let end = page.at(5300);
        assert_ne!(start, end);
        assert!(page.idle());
    }
}

#[test]
fn an_aligned_list_opens_and_closes_at_once() {
    let _lock = preference();
    let select = Select::new()
        .aria_label("Fruit")
        .item(SelectOption::new("apple", "Apple"));
    let mut page = page(
        Mikui::new().child(View::new().class("w-96 p-8").child(select)),
        of_type("select"),
    );
    let closed = page.at(0);
    let trigger = page.center();
    page.time.set(1000);
    page.click(trigger);
    let opened = page.at(1000);
    assert!(opened.len() > closed.len());
    assert_eq!(opened, page.at(1050));
    assert!(page.app.apply_escape_press());
    page.at(2000);
    assert_eq!(page.at(2000), page.at(2300));
    assert!(page.idle());
}

/// A native window composites a moving list as one group, which nothing
/// inside it may nest in.
#[test]
fn a_moving_list_is_one_layer_also_with_a_disabled_item() {
    let _lock = preference();
    let select = Select::new()
        .aria_label("Fruit")
        .align_item_with_trigger(false)
        .item(SelectOption::new("apple", "Apple"))
        .item(SelectOption::new("banana", "Banana").disabled(true));
    let mut page = page(
        Mikui::new().child(View::new().class("w-96 p-8").child(select)),
        of_type("select"),
    );
    page.at(0);
    let trigger = page.center();
    for (millis, action) in [(1000, "open"), (2000, "close")] {
        page.time.set(millis);
        if action == "open" {
            page.click(trigger);
        } else {
            assert!(page.app.apply_escape_press());
        }
        page.at(millis);
        let primitives = walked_with_layers(&mut page, millis + 50);
        let mut depth = 0;
        let mut layers = 0;
        for primitive in &primitives {
            match primitive {
                Primitive::PushLayer(marker) => {
                    depth += 1;
                    layers += 1;
                    assert!(marker.opacity > 0. && marker.opacity < 1., "{action}");
                }
                Primitive::PopLayer => depth -= 1,
                _ => {}
            }
            assert!(depth <= 1, "{action}: a layer inside a layer");
        }
        assert_eq!((layers, depth), (1, 0), "{action}");
        assert!(
            crate::scene_rules::validate_layer_primitives(&primitives).is_ok(),
            "{action}"
        );
    }
}

/// The scene of a host that can composite layers, at `millis`.
fn walked_with_layers(page: &mut Page, millis: u64) -> Vec<Primitive> {
    let registry = page.app.registry.as_ref().unwrap();
    let core = page.app.core.as_ref().unwrap();
    let offsets = std::collections::HashMap::new();
    let options = crate::walker::WalkOptions {
        viewport: Size::new(600., 500.),
        theme: page.app.theme,
        text_system: page.app.text_system.as_ref(),
        slug_font_id: None,
        slug_font_id_bold: None,
        slug_font_id_medium: None,
        caret_visible: true,
        focus_ring_fade_delta: 1.0,
        scroll_offsets: &offsets,
        hovered_node: None,
        armed_node: None,
        focused_node: None,
        root_backdrop: None,
        blend_space: crate::components::BlendSpace::Linear,
    };
    registry.begin_frame(Duration::from_millis(millis));
    let (output, _) = crate::walker::walk_app_tree_windowed_with_capabilities(
        core.borrow_mut().tree_mut(),
        registry,
        &options,
        None,
        true,
    )
    .expect("walks");
    registry.commit_frame();
    output.scene.primitives
}

/// A walk replays what did not change, without asking its renderers again.
#[test]
fn what_stood_still_while_something_else_moved_still_moves() {
    let _lock = preference();
    let core = Mikui::new()
        .child(View::new().child(Toggle::new().label("First")))
        .child(View::new().child(Toggle::new().label("Second")));
    let toggles: Vec<NodeId> = core
        .tree()
        .nodes()
        .filter(|node| matches!(&node.kind, NodeKind::Custom { type_name, .. } if type_name == "toggle"))
        .map(|node| node.id)
        .collect();
    let mut page = page(core, |_| toggles[0]);
    page.at(0);
    page.set("checked", true);
    for millis in [1000, 1050, 1100, 1200, 1300] {
        page.at(millis);
    }
    page.node = toggles[1];
    let before = page.at(1400);
    page.set("checked", true);
    let start = page.at(2000);
    assert!(!page.idle(), "the second Switch moves too");
    let middle = page.at(2075);
    let end = page.at(2150);
    assert!(page.idle());
    assert_ne!(start, middle);
    assert_ne!(middle, end);
    assert_ne!(before, end);
}

#[test]
fn a_list_still_moves_after_frames_that_replayed_it() {
    let _lock = preference();
    let select = Select::new()
        .aria_label("Fruit")
        .align_item_with_trigger(false)
        .item(SelectOption::new("apple", "Apple"));
    let core = Mikui::new()
        .child(View::new().child(Toggle::new().label("Elsewhere")))
        .child(View::new().class("w-96 p-8").child(select));
    let toggle = of_type("toggle")(core.tree());
    let mut page = page(core, of_type("select"));
    let trigger_node = page.node;
    let elsewhere = |page: &mut Page, from: u64, checked: bool| {
        page.node = toggle;
        page.set("checked", checked);
        for millis in [from, from + 50, from + 100, from + 200, from + 300] {
            page.at(millis);
        }
        page.node = trigger_node;
    };
    page.at(0);
    let trigger = page.center();
    elsewhere(&mut page, 500, true);

    page.time.set(1000);
    page.click(trigger);
    let opening = page.at(1000);
    assert!(!page.idle(), "the entrance runs");
    let open = page.at(1200);
    assert_ne!(opening, open);

    elsewhere(&mut page, 1500, false);
    page.time.set(2000);
    assert!(page.app.apply_escape_press());
    let closing = page.at(2000);
    assert!(!page.idle(), "the exit runs");
    assert!(closing.len() > page.at(2200).len());
}
