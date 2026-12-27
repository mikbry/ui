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

fn scroll_fixture(menu: MenuList, nested: bool) -> (WgpuApp, NodeId) {
    use mikui_core::components::View;
    let inner = ScrollArea::new().class("h-32").child(menu);
    let core = if nested {
        Mikui::new().child(
            ScrollArea::new()
                .class("h-64")
                .child(View::new().class("h-48 shrink-0"))
                .child(inner.class("h-32 shrink-0"))
                .child(View::new().class("h-48 shrink-0")),
        )
    } else {
        Mikui::new().child(inner)
    };
    let id = core
        .tree()
        .nodes()
        .find(|node| matches!(&node.kind, NodeKind::Custom { type_name, .. } if type_name == "menu_list"))
        .unwrap()
        .id;
    let mut app = WgpuApp::with_app_tree(core, WgpuRendererRegistry::with_defaults());
    assert!(app.update_frame());
    (app, id)
}

fn ten_items() -> MenuList {
    (0..10).fold(MenuList::new(), |menu, index| {
        menu.item(format!("Item {index}"))
    })
}

/// Read the renderer's actual highlight, rather than deriving the expected
/// row from the scroll implementation's own arithmetic or clipped hit entries.
fn assert_selected_row_visible(app: &WgpuApp, id: NodeId) {
    let row = app
        .scene()
        .primitives
        .iter()
        .find_map(|primitive| match primitive {
            crate::types::Primitive::Quad(quad) if quad.fill == app.theme().tokens.accent => {
                Some(quad.rect)
            }
            _ => None,
        })
        .expect("an enabled selected row must be painted");
    let areas = app.ancestor_scroll_areas(id);
    assert!(!areas.is_empty());
    for (area, _) in areas {
        let viewport = app.scroll_viewports[&area].rect;
        assert!(
            row.origin.y >= viewport.origin.y - 0.01
                && row.height_end() <= viewport.height_end() + 0.01,
            "selected row {row:?} must fit inside ancestor {area:?}: {viewport:?}"
        );
    }
    assert!(app
        .hit_tests
        .iter()
        .any(|hit| hit.node == id && hit.rect == row));
}

#[test]
fn tab_into_ten_item_menu_keeps_initial_selected_row_visible() {
    for selected in [0, 9] {
        for reverse in [false, true] {
            let (mut app, id) = scroll_fixture(ten_items().selected_index(selected), false);
            if !reverse {
                assert!(app.apply_tab_press(false)); // ScrollArea
            }
            assert!(app.apply_tab_press(reverse));
            assert_eq!(app.focused_node, Some(id));
            app.update_frame();
            assert_selected_row_visible(&app, id);
            if selected == 0 {
                assert!(app.scroll_offsets.values().all(|offset| *offset == 0.0));
            }
        }
    }
}

#[test]
fn menu_navigation_scrolls_both_directions_and_wraps_through_nested_ancestors() {
    for nested in [false, true] {
        let seen = Rc::new(RefCell::new(Vec::new()));
        let seen_in = Rc::clone(&seen);
        let (mut app, id) = scroll_fixture(
            ten_items().on_select(move |index| seen_in.borrow_mut().push(index)),
            nested,
        );
        assert!(app.apply_tab_press(true));
        assert_eq!(app.focused_node, Some(id));
        app.update_frame();
        assert_selected_row_visible(&app, id);
        let space = PhysicalKey::Code(KeyCode::Space);
        app.route_activation_key(space, true, false, false);
        for (code, selected) in [(KeyCode::ArrowUp, 9), (KeyCode::ArrowDown, 0)]
            .into_iter()
            .chain((1..10).map(|index| (KeyCode::ArrowDown, index)))
            .chain((0..9).rev().map(|index| (KeyCode::ArrowUp, index)))
        {
            assert!(app.apply_custom_control_key_down(PhysicalKey::Code(code), true));
            app.update_frame();
            assert_eq!(props(&app, id)["selected_index"], selected);
            assert_selected_row_visible(&app, id);
        }
        app.route_activation_key(space, false, false, false);
        assert!(seen.borrow().is_empty(), "navigation cancels the old press");
        app.apply_custom_control_key_down(PhysicalKey::Code(KeyCode::ArrowUp), false);
        app.update_frame();
        assert_selected_row_visible(&app, id);
        assert_eq!(
            app.route_activation_key(space, true, false, false),
            Some(true)
        );
        app.update_frame();
        assert_eq!(
            app.route_activation_key(space, false, false, false),
            Some(true)
        );
        assert_eq!(
            *seen.borrow(),
            [9],
            "release confirms the visible row after re-layout"
        );
        assert!(app.apply_tab_press(false)); // leave for outer ScrollArea
        app.update_frame();
        assert!(app.apply_tab_press(true));
        assert_eq!(app.focused_node, Some(id));
        app.update_frame();
        assert_selected_row_visible(&app, id);
    }
}

#[test]
fn menu_focus_scrolls_effective_enabled_row_and_navigation_skips_disabled_rows() {
    for selection in [
        serde_json::Value::Null,
        serde_json::json!(99),
        serde_json::json!(0),
    ] {
        let menu = (0..10).fold(MenuList::new(), |menu, index| {
            if index < 6 || index == 8 {
                menu.item_disabled(format!("Disabled {index}"))
            } else {
                menu.item(format!("Item {index}"))
            }
        });
        let (mut app, id) = scroll_fixture(menu, false);
        let mut updated = props(&app, id);
        updated["selected_index"] = selection;
        app.core
            .as_ref()
            .unwrap()
            .borrow_mut()
            .tree_mut()
            .set_custom_props(id, &updated);
        app.update_frame();
        app.apply_tab_press(true);
        assert_eq!(app.focused_node, Some(id));
        app.update_frame();
        assert_selected_row_visible(&app, id);
        for (code, selected) in [
            (KeyCode::ArrowDown, 7),
            (KeyCode::ArrowDown, 9),
            (KeyCode::ArrowDown, 6),
            (KeyCode::ArrowUp, 9),
        ] {
            app.apply_custom_control_key_down(PhysicalKey::Code(code), false);
            app.update_frame();
            assert_eq!(props(&app, id)["selected_index"], selected);
            assert_selected_row_visible(&app, id);
        }
    }
}

#[test]
fn menu_navigation_scroll_uses_current_layout_after_items_grow() {
    let (mut app, id) = scroll_fixture(ten_items(), false);
    app.apply_tab_press(true);
    app.update_frame();
    let mut updated = props(&app, id);
    updated["items"]
        .as_array_mut()
        .unwrap()
        .extend((10..14).map(|index| serde_json::json!(format!("Item {index}"))));
    app.core
        .as_ref()
        .unwrap()
        .borrow_mut()
        .tree_mut()
        .set_custom_props(id, &updated);
    // Deliberately navigate before the next projection: both the natural
    // menu height and ScrollArea content length are stale until rebuilt.
    assert!(app.apply_custom_control_key_down(PhysicalKey::Code(KeyCode::ArrowUp), false));
    app.update_frame();
    assert_eq!(props(&app, id)["selected_index"], 13);
    assert_selected_row_visible(&app, id);
}

#[test]
fn menu_without_effective_selection_has_no_focus_scroll_target() {
    for menu in [
        MenuList::new(),
        MenuList::new().item_disabled("A"),
        ten_items().disabled(true),
    ] {
        let (mut app, id) = scroll_fixture(menu, false);
        let original = app.scroll_offsets.clone();
        assert!(!app.focus_order().contains(&id));
        assert!(!app.scroll_into_view(id));
        assert_eq!(app.scroll_offsets, original);
    }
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
    // `ring/50` mixed over the page as CSS mixes it, solved for the linear
    // target.
    let ring_color = crate::components::halo_color(
        app.theme()
            .tokens
            .primary_ring
            .multiply_alpha(crate::components::FOCUS_RING_HALO_ALPHA),
        crate::walker::seed_ambient_background(app.theme(), None),
        crate::components::BlendSpace::Linear,
    );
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
