use super::*;
use mikui_core::components::{Button, MenuList, Mikui, ScrollArea};
use std::cell::RefCell;

fn fixture() -> (WgpuApp, NodeId, Rc<RefCell<Vec<usize>>>) {
    let seen = Rc::new(RefCell::new(Vec::new()));
    let seen_in = Rc::clone(&seen);
    let core = Mikui::new()
        .child(Button::new("Before").on_press(|| {}))
        .child(
            MenuList::new()
                .item("Same")
                .item_disabled("Disabled")
                .item("Same")
                .on_select(move |index| seen_in.borrow_mut().push(index)),
        )
        .child(MenuList::new())
        .child(MenuList::new().item_disabled("Inert"))
        .child(MenuList::new().item("Disabled menu").disabled(true))
        .child(MenuList::new().item("Hidden").class("hidden"))
        .child(Button::new("After").on_press(|| {}));
    let id = core.tree().get(core.tree().root()).unwrap().children[1];
    let mut app = WgpuApp::with_app_tree(core, WgpuRendererRegistry::with_defaults());
    assert!(app.update_frame());
    assert!(app.apply_tab_press(false));
    assert!(app.apply_tab_press(false));
    assert_eq!(app.focused_node, Some(id));
    (app, id, seen)
}

fn props(app: &WgpuApp, id: NodeId) -> serde_json::Value {
    let core = app.core.as_ref().unwrap().borrow();
    let NodeKind::Custom { props, .. } = &core.tree().get(id).unwrap().kind else {
        panic!("menu")
    };
    props.clone()
}

#[test]
fn menu_is_one_tab_stop_and_navigation_persists_across_projection() {
    let (mut app, id, seen) = fixture();
    assert_eq!(app.focus_order().len(), 3);
    assert_eq!(props(&app, id)["selected_index"], 0);
    for (code, selected) in [
        (KeyCode::ArrowDown, 2),
        (KeyCode::ArrowDown, 0),
        (KeyCode::ArrowUp, 2),
    ] {
        assert!(app.apply_custom_control_key_down(PhysicalKey::Code(code), true));
        assert!(app.update_frame());
        assert_eq!(props(&app, id)["selected_index"], selected);
    }
    assert!(seen.borrow().is_empty());
    assert!(app.apply_tab_press(false));
    assert_ne!(app.focused_node, Some(id));
    assert!(app.apply_tab_press(true));
    assert_eq!(app.focused_node, Some(id));
    assert_eq!(props(&app, id)["selected_index"], 2);
}

#[test]
fn menu_release_matches_physical_key_and_suppresses_repeats() {
    for code in [KeyCode::Enter, KeyCode::NumpadEnter, KeyCode::Space] {
        let (mut app, id, seen) = fixture();
        let physical = PhysicalKey::Code(code);
        assert_eq!(
            app.route_activation_key(physical, false, false, false),
            None
        );
        assert_eq!(
            app.route_activation_key(physical, true, true, false),
            Some(false)
        );
        assert_eq!(app.route_activation_key(physical, true, false, true), None);
        assert_eq!(
            app.route_activation_key(physical, true, false, false),
            Some(true)
        );
        assert_eq!(
            app.route_activation_key(physical, true, true, false),
            Some(false)
        );
        assert!(seen.borrow().is_empty());
        let other = PhysicalKey::Code(if code == KeyCode::Space {
            KeyCode::Enter
        } else {
            KeyCode::Space
        });
        assert_eq!(
            app.route_activation_key(other, false, false, false),
            Some(false)
        );
        assert!(app.key_pressed_button.is_some());
        assert!(app.update_frame());
        assert_eq!(app.focused_node, Some(id));
        assert_eq!(
            app.route_activation_key(physical, false, false, false),
            Some(true)
        );
        assert_eq!(*seen.borrow(), [0]);
        assert_eq!(
            app.route_activation_key(physical, false, false, false),
            None
        );
    }
}

#[test]
fn menu_cancel_does_not_activate_a_different_or_recovered_item() {
    for change in [
        "navigate",
        "selection",
        "items",
        "disable_item",
        "disable_menu",
        "hidden",
        "remove",
        "tab",
        "escape",
        "blur",
        "pointer",
    ] {
        let (mut app, id, seen) = fixture();
        let space = PhysicalKey::Code(KeyCode::Space);
        assert_eq!(
            app.route_activation_key(space, true, false, false),
            Some(true)
        );
        let original = props(&app, id);
        let mut changed = original.clone();
        match change {
            "navigate" => {
                app.apply_custom_control_key_down(PhysicalKey::Code(KeyCode::ArrowDown), false);
            }
            "selection" => changed["selected_index"] = serde_json::json!(2),
            "items" => changed["items"][0] = serde_json::json!("Replacement"),
            "disable_item" => changed["item_disabled"][0] = serde_json::json!(true),
            "disable_menu" => changed["disabled"] = serde_json::json!(true),
            "hidden" => {
                app.core
                    .as_ref()
                    .unwrap()
                    .borrow_mut()
                    .tree_mut()
                    .set_class(id, "hidden")
                    .unwrap();
            }
            "remove" => {
                app.core
                    .as_ref()
                    .unwrap()
                    .borrow_mut()
                    .tree_mut()
                    .remove_node(id)
                    .unwrap();
            }
            "tab" => {
                app.apply_tab_press(false);
            }
            "escape" => {
                app.apply_escape_press();
            }
            "blur" => {
                app.set_focused_node(None);
            }
            "pointer" => {
                app.handle_mouse_press(
                    crate::types::Point::new(-100.0, -100.0),
                    std::time::Instant::now(),
                );
            }
            _ => unreachable!(),
        }
        if changed != original {
            app.core
                .as_ref()
                .unwrap()
                .borrow_mut()
                .tree_mut()
                .set_custom_props(id, &changed);
        }
        app.update_frame();
        assert!(app.key_pressed_button.is_none(), "{change}");
        if change != "remove" {
            let mut core = app.core.as_ref().unwrap().borrow_mut();
            core.tree_mut().set_custom_props(id, &original);
            core.tree_mut().set_class(id, "").unwrap();
        }
        app.set_focused_node(Some(id));
        app.update_frame();
        app.route_activation_key(space, false, false, false);
        assert!(seen.borrow().is_empty(), "{change}");
    }
}

#[test]
fn menu_row_geometry_blocks_disabled_and_selects_the_release_row() {
    let (mut app, id, seen) = fixture();
    let hits: Vec<_> = app
        .hit_tests
        .iter()
        .filter(|hit| hit.node == id)
        .cloned()
        .collect();
    assert_eq!(hits.len(), 3);
    assert!(hits[1].disabled);
    let cursor = |index: usize| {
        crate::types::Point::new(
            hits[index].rect.origin.x + 2.0,
            hits[index].rect.origin.y + 2.0,
        )
    };
    assert!(crate::pointer::hit_test(&app.hit_tests, cursor(1)).is_none());
    app.pointer
        .update_cursor_raw(cursor(2).x as f64, cursor(2).y as f64);
    app.handle_mouse_press(cursor(2), std::time::Instant::now());
    app.handle_mouse_release(cursor(2));
    assert_eq!(*seen.borrow(), [2]);
    assert_eq!(props(&app, id)["selected_index"], 2);
    assert_eq!(app.focused_node, Some(id));
}

#[test]
fn cached_menu_paints_live_highlight_and_keyboard_focus() {
    use crate::types::Primitive;
    let (mut app, id, _) = fixture();
    app.update_frame();
    let ring_color = app
        .theme()
        .tokens
        .primary_ring
        .multiply_alpha(crate::components::FOCUS_RING_HALO_ALPHA);
    let has_ring = |app: &WgpuApp| {
        app.scene().primitives.iter().any(|primitive| {
        matches!(primitive, Primitive::Quad(quad) if quad.stroke.is_some_and(|stroke| stroke.color == ring_color))
    })
    };
    assert!(has_ring(&app));
    let highlight_rect = |app: &WgpuApp| {
        app.scene()
            .primitives
            .iter()
            .find_map(|primitive| match primitive {
                Primitive::Quad(quad) if quad.fill == app.theme().tokens.accent => Some(quad.rect),
                _ => None,
            })
            .unwrap()
    };
    let first = highlight_rect(&app);
    app.apply_custom_control_key_down(PhysicalKey::Code(KeyCode::ArrowDown), false);
    app.update_frame();
    let last = highlight_rect(&app);
    let last_hit = app
        .hit_tests
        .iter()
        .filter(|hit| hit.node == id)
        .nth(2)
        .unwrap();
    assert_eq!(last, last_hit.rect);
    assert!(last.origin.y > first.origin.y);
    assert!(app.sync_focused_node_on_click(None));
    app.update_frame();
    assert!(!has_ring(&app));
    assert_eq!(highlight_rect(&app), last, "blur retains live selection");
}

#[test]
fn menu_release_revalidates_without_projection_and_handlerless_still_navigates() {
    let (mut app, id, seen) = fixture();
    let space = PhysicalKey::Code(KeyCode::Space);
    app.route_activation_key(space, true, false, false);
    let mut updated = props(&app, id);
    updated["selected_index"] = serde_json::json!(2);
    app.core
        .as_ref()
        .unwrap()
        .borrow_mut()
        .tree_mut()
        .set_custom_props(id, &updated);
    app.route_activation_key(space, false, false, false);
    assert!(seen.borrow().is_empty());
    updated["item_actions"] = serde_json::json!([null, null, null]);
    app.core
        .as_ref()
        .unwrap()
        .borrow_mut()
        .tree_mut()
        .set_custom_props(id, &updated);
    assert_eq!(
        app.route_activation_key(space, true, false, false),
        Some(true)
    );
    assert_eq!(
        app.route_activation_key(space, false, false, false),
        Some(true)
    );
    assert!(seen.borrow().is_empty());
    assert_eq!(props(&app, id)["selected_index"], 2);
}

#[test]
fn menu_release_reads_the_live_handler_for_the_original_slot() {
    let (mut app, id, seen) = fixture();
    let called = Rc::new(RefCell::new(false));
    let called_in = Rc::clone(&called);
    let space = PhysicalKey::Code(KeyCode::Space);
    app.route_activation_key(space, true, false, false);
    let mut updated = props(&app, id);
    {
        let mut core = app.core.as_ref().unwrap().borrow_mut();
        let action = core
            .tree_mut()
            .actions_mut()
            .register_local(move |_| *called_in.borrow_mut() = true);
        updated["item_actions"][0] = serde_json::json!(action);
        core.tree_mut().set_custom_props(id, &updated);
    }
    app.update_frame();
    assert!(app.key_pressed_button.is_some());
    assert_eq!(
        app.route_activation_key(space, false, false, false),
        Some(true)
    );
    assert!(*called.borrow());
    assert!(seen.borrow().is_empty());
}

#[test]
fn windowed_menu_has_one_stop_per_row_and_old_release_cannot_reach_reused_slot() {
    let seen = Rc::new(RefCell::new(Vec::new()));
    let seen_in = Rc::clone(&seen);
    let core = Mikui::new().child(
        ScrollArea::windowed(80, std::num::NonZeroU32::new(128).unwrap(), move |row| {
            let seen = Rc::clone(&seen_in);
            MenuList::new()
                .item("First")
                .item_disabled("Disabled")
                .item("Last")
                .on_select(move |index| seen.borrow_mut().push((row, index)))
        })
        .class("h-32"),
    );
    let mut app = WgpuApp::with_app_tree(core, WgpuRendererRegistry::with_defaults());
    app.update_frame();
    app.apply_tab_press(false); // ScrollArea
    app.apply_tab_press(false); // first MenuList
    let old = app.focused_node.unwrap();
    let space = PhysicalKey::Code(KeyCode::Space);
    app.route_activation_key(space, true, false, false);
    for _ in 0..79 {
        app.apply_tab_press(false);
        app.update_frame();
    }
    assert_ne!(app.focused_node, Some(old));
    assert!(app.key_pressed_button.is_none());
    app.route_activation_key(space, false, false, false);
    assert!(seen.borrow().is_empty());
    app.route_activation_key(space, true, false, false);
    app.route_activation_key(space, false, false, false);
    assert_eq!(*seen.borrow(), [(79, 0)]);
}

#[test]
fn newly_opened_modal_cancels_menu_activation_and_blocks_navigation() {
    use mikui_core::components::{alert_dialog, AlertDialog};
    let seen = Rc::new(RefCell::new(Vec::new()));
    let seen_in = Rc::clone(&seen);
    let core = Mikui::new()
        .child(
            MenuList::new()
                .item("A")
                .item("B")
                .on_select(move |index| seen_in.borrow_mut().push(index)),
        )
        .child(AlertDialog::new("Open"));
    let id = core.tree().get(core.tree().root()).unwrap().children[0];
    let dialog = core
        .tree()
        .nodes()
        .find(|node| {
            matches!(&node.kind,
        NodeKind::Custom { type_name, .. } if type_name == "alert_dialog_trigger")
        })
        .unwrap()
        .id;
    let mut app = WgpuApp::with_app_tree(core, WgpuRendererRegistry::with_defaults());
    app.update_frame();
    app.apply_tab_press(false);
    let space = PhysicalKey::Code(KeyCode::Space);
    assert_eq!(
        app.route_activation_key(space, true, false, false),
        Some(true)
    );
    alert_dialog::open_alert_dialog(app.core.as_ref().unwrap().borrow_mut().tree_mut(), dialog);
    assert!(!app.apply_custom_control_key_down(PhysicalKey::Code(KeyCode::ArrowDown), false));
    app.update_frame();
    assert!(app.key_pressed_button.is_none());
    app.route_activation_key(space, false, false, false);
    assert!(seen.borrow().is_empty());
    assert_eq!(props(&app, id)["selected_index"], 0);
    assert_eq!(app.focus_order().len(), 2, "modal still owns its two stops");
}
