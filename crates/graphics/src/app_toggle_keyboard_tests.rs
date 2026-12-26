use super::*;
use mikui_core::components::{Button, Mikui, ScrollArea, Toggle, View};
use std::cell::Cell;

fn fixture() -> (WgpuApp, NodeId, NodeId) {
    let core = Mikui::new().child(View::new().child(Toggle::new().label("Power")));
    let parent = core.tree().get(core.tree().root()).unwrap().children[0];
    let id = core.tree().get(parent).unwrap().children[0];
    let mut app = WgpuApp::with_app_tree(core, WgpuRendererRegistry::with_defaults());
    assert!(app.update_frame());
    assert!(app.apply_tab_press(false));
    assert_eq!(app.focused_node, Some(id));
    (app, parent, id)
}

fn checked(app: &WgpuApp, id: NodeId) -> bool {
    let core = app.core.as_ref().unwrap().borrow();
    let NodeKind::Custom { props, .. } = &core.tree().get(id).unwrap().kind else {
        panic!("expected Toggle")
    };
    props["checked"].as_bool().unwrap()
}

#[test]
fn toggle_keyboard_release_matches_physical_key_and_suppresses_repeat() {
    for (code, key) in [
        (KeyCode::Space, " "),
        (KeyCode::Enter, "Enter"),
        (KeyCode::NumpadEnter, "Enter"),
    ] {
        let (mut app, _, id) = fixture();
        let physical = PhysicalKey::Code(code);
        assert_eq!(
            app.route_activation_key(physical, false, false, false),
            None
        );
        assert_eq!(app.route_activation_key(physical, true, false, true), None);
        assert_eq!(
            app.route_activation_key(physical, true, true, false),
            Some(false)
        );
        assert!(!checked(&app, id));
        assert_eq!(
            app.route_activation_key(physical, true, false, false),
            Some(true)
        );
        assert_eq!(app.armed_node, Some(id));
        assert!(!checked(&app, id));
        assert!(!app.handle_activation_key(physical, key, true, true));
        let other = PhysicalKey::Code(if code == KeyCode::Space {
            KeyCode::Enter
        } else {
            KeyCode::Space
        });
        assert!(!app.handle_activation_key(
            other,
            if code == KeyCode::Space { "Enter" } else { " " },
            true,
            false
        ));
        assert!(!app.handle_activation_key(other, key, false, false));
        assert!(app.key_pressed_button.is_some());
        assert_eq!(app.route_activation_key(physical, false, false, true), None);
        assert_eq!(
            app.route_activation_key(physical, false, false, false),
            Some(true)
        );
        assert!(checked(&app, id), "handlerless release must mutate");
        assert_eq!(app.armed_node, None);
        assert_eq!(
            app.route_activation_key(physical, false, false, false),
            None
        );
    }
}

#[test]
fn toggle_keyboard_release_reads_live_value_and_handler() {
    let seen = Rc::new(Cell::new(0));
    let (mut app, _, id) = fixture();
    let space = PhysicalKey::Code(KeyCode::Space);
    assert!(app.handle_activation_key(space, " ", true, false));
    {
        let mut core = app.core.as_ref().unwrap().borrow_mut();
        let seen = Rc::clone(&seen);
        let action = core
            .tree_mut()
            .actions_mut()
            .register_local(move |_| seen.set(seen.get() + 1));
        assert!(core.tree_mut().set_custom_props(
            id,
            &serde_json::json!({
                "checked": true, "on_uncheck_action": action, "label": "Updated"
            })
        ));
    }
    assert!(app.update_frame());
    assert!(app.key_pressed_button.is_some());
    assert!(app.handle_activation_key(space, " ", false, false));
    assert!(!checked(&app, id));
    assert_eq!(seen.get(), 1);
    assert!(!app.handle_activation_key(space, " ", false, false));
    assert_eq!(seen.get(), 1);
}

#[test]
fn handlerless_toggle_keyboard_release_requests_redraw_with_a_pointer_arm() {
    let (mut app, _, id) = fixture();
    let rect = app
        .hit_tests
        .iter()
        .find(|hit| hit.node == id)
        .unwrap()
        .rect;
    let cursor = crate::types::Point::new(
        rect.origin.x + rect.size.width * 0.5,
        rect.origin.y + rect.size.height * 0.5,
    );
    assert_eq!(app.pointer.on_press(&app.hit_tests, cursor), Some(id));
    assert!(app.update_armed_node());
    let space = PhysicalKey::Code(KeyCode::Space);
    assert!(
        !app.handle_activation_key(space, " ", true, false),
        "pointer already paints the pressed state"
    );
    assert!(
        app.handle_activation_key(space, " ", false, false),
        "handlerless mutation still needs redraw"
    );
    assert!(checked(&app, id));
}

#[test]
fn toggle_projection_cancels_observed_ineligibility_even_after_recovery() {
    for invalidation in ["disabled", "hidden", "ancestor", "detached", "kind"] {
        let (mut app, parent, id) = fixture();
        let space = PhysicalKey::Code(KeyCode::Space);
        assert!(app.handle_activation_key(space, " ", true, false));
        {
            let mut core = app.core.as_ref().unwrap().borrow_mut();
            let tree = core.tree_mut();
            match invalidation {
                "disabled" => {
                    tree.set_custom_props(
                        id,
                        &serde_json::json!({"checked": false, "disabled": true}),
                    );
                }
                "hidden" => {
                    tree.set_class(id, "hidden").unwrap();
                }
                "ancestor" => {
                    tree.set_class(parent, "hidden").unwrap();
                }
                "detached" => {
                    tree.get_mut(parent).unwrap().children.clear();
                    tree.mark_dirty();
                }
                "kind" => {
                    tree.get_mut(id).unwrap().kind = NodeKind::Custom {
                        type_name: "checkbox".into(),
                        props: serde_json::json!({}),
                    };
                    tree.mark_dirty();
                }
                _ => unreachable!(),
            }
        }
        assert!(app.update_frame());
        assert!(app.key_pressed_button.is_none(), "{invalidation}");
        assert_eq!(app.armed_node, None, "{invalidation}");
        {
            let mut core = app.core.as_ref().unwrap().borrow_mut();
            let tree = core.tree_mut();
            tree.set_class(parent, "").unwrap();
            tree.set_class(id, "").unwrap();
            tree.get_mut(parent).unwrap().children = vec![id];
            tree.get_mut(id).unwrap().kind = NodeKind::Custom {
                type_name: "toggle".into(),
                props: serde_json::json!({"checked": false}),
            };
            tree.mark_dirty();
        }
        app.set_focused_node(Some(id));
        assert!(app.update_frame());
        assert!(!app.handle_activation_key(space, " ", true, true));
        assert!(!app.handle_activation_key(space, " ", false, false));
        assert!(
            !checked(&app, id),
            "{invalidation} must not resurrect on recovery"
        );
    }
}

#[test]
fn toggle_release_rechecks_ineligibility_without_an_intervening_projection() {
    for invalidation in ["disabled", "hidden", "kind", "removed"] {
        let (mut app, _, id) = fixture();
        let space = PhysicalKey::Code(KeyCode::Space);
        assert!(app.handle_activation_key(space, " ", true, false));
        {
            let mut core = app.core.as_ref().unwrap().borrow_mut();
            let tree = core.tree_mut();
            match invalidation {
                "disabled" => {
                    tree.set_custom_props(
                        id,
                        &serde_json::json!({"checked": false, "disabled": true}),
                    );
                }
                "hidden" => {
                    tree.set_class(id, "hidden").unwrap();
                }
                "kind" => {
                    tree.get_mut(id).unwrap().kind = NodeKind::Custom {
                        type_name: "checkbox".into(),
                        props: serde_json::json!({"checked": false}),
                    };
                }
                "removed" => {
                    tree.remove_node(id).unwrap();
                }
                _ => unreachable!(),
            }
        }
        app.handle_activation_key(space, " ", false, false);
        assert!(app.key_pressed_button.is_none());
        assert_eq!(app.armed_node, None);
        if invalidation != "removed" {
            assert!(!checked(&app, id));
        }
    }
}

#[test]
fn toggle_keyboard_does_not_transfer_to_reallocated_generation_or_button() {
    for replace_with_button in [false, true] {
        let (mut app, parent, id) = fixture();
        let space = PhysicalKey::Code(KeyCode::Space);
        assert!(app.handle_activation_key(space, " ", true, false));
        let replacement = {
            let mut core = app.core.as_ref().unwrap().borrow_mut();
            let tree = core.tree_mut();
            if replace_with_button {
                let action = tree
                    .actions_mut()
                    .register_local(|_| panic!("must not activate replacement"));
                tree.get_mut(id).unwrap().kind = NodeKind::Button(mikui_runtime::ButtonProps {
                    label: "replacement".into(),
                    variant: mikui_runtime::ButtonVariant::Primary,
                    on_press: Some(action),
                    disabled: false,
                    details: None,
                });
                id
            } else {
                tree.remove_node(id).unwrap();
                let new_id = tree
                    .push_custom(parent, "toggle", serde_json::json!({"checked": false}), "")
                    .unwrap();
                assert_eq!(new_id.index(), id.index());
                assert_ne!(new_id.generation(), id.generation());
                new_id
            }
        };
        app.focused_node = Some(replacement);
        app.handle_activation_key(space, " ", false, false);
        if !replace_with_button {
            assert!(!checked(&app, replacement));
        }
        assert!(app.key_pressed_button.is_none());
    }
}

#[test]
fn toggle_keyboard_cancels_on_escape_focus_pointer_and_window_blur() {
    for interruption in ["escape", "focus", "pointer", "blur"] {
        let (mut app, _, id) = fixture();
        let space = PhysicalKey::Code(KeyCode::Space);
        assert!(app.handle_activation_key(space, " ", true, false));
        match interruption {
            "escape" => {
                app.apply_escape_press();
            }
            "focus" => {
                app.set_focused_node(None);
                app.set_focused_node(Some(id));
            }
            "pointer" => {
                app.handle_mouse_press(
                    crate::types::Point::new(-100.0, -100.0),
                    std::time::Instant::now(),
                );
            }
            "blur" => {
                assert!(app.cancel_pending_activation_key());
            }
            _ => unreachable!(),
        }
        assert!(app.key_pressed_button.is_none(), "{interruption}");
        app.handle_activation_key(space, " ", false, false);
        assert!(!checked(&app, id));
    }
}

#[test]
fn toggle_unobserved_roundtrip_preserves_the_release_gesture() {
    let (mut app, _, id) = fixture();
    let space = PhysicalKey::Code(KeyCode::Space);
    assert!(app.handle_activation_key(space, " ", true, false));
    {
        let mut core = app.core.as_ref().unwrap().borrow_mut();
        let NodeKind::Custom { props, .. } = &mut core.tree_mut().get_mut(id).unwrap().kind else {
            unreachable!()
        };
        props["disabled"] = serde_json::json!(true);
        props["disabled"] = serde_json::json!(false);
        core.tree_mut().mark_dirty();
    }
    assert!(app.update_frame());
    assert!(app.handle_activation_key(space, " ", false, false));
    assert!(checked(&app, id));
}

#[test]
fn toggle_focus_paints_a_ring_and_a_held_key_changes_nothing() {
    let (mut app, _, id) = fixture();
    app.set_focused_node(None);
    app.rebuild_scene_from_tree();
    let idle = app.scene.primitives.clone();
    app.set_focused_node(Some(id));
    app.rebuild_scene_from_tree();
    let focused = app.scene.primitives.clone();
    assert_ne!(idle, focused, "keyboard focus must paint a ring");
    let space = PhysicalKey::Code(KeyCode::Space);
    assert!(app.handle_activation_key(space, " ", true, false));
    app.rebuild_scene_from_tree();
    assert_eq!(
        focused, app.scene.primitives,
        "the reference shows nothing on a held switch"
    );
    assert!(!checked(&app, id));
    app.cancel_pending_activation_key();
    app.rebuild_scene_from_tree();
    assert_eq!(focused, app.scene.primitives);
}

#[test]
fn toggle_keyboard_respects_a_newly_opened_alert_dialog() {
    use mikui_core::components::{alert_dialog, AlertDialog};
    let core = Mikui::new()
        .child(Toggle::new())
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
    assert!(app.update_frame());
    assert!(app.apply_tab_press(false));
    let space = PhysicalKey::Code(KeyCode::Space);
    assert!(app.handle_activation_key(space, " ", true, false));
    {
        let mut core = app.core.as_ref().unwrap().borrow_mut();
        assert!(alert_dialog::open_alert_dialog(core.tree_mut(), dialog));
    }
    app.rebuild_scene_from_tree();
    assert!(app.key_pressed_button.is_none());
    app.handle_activation_key(space, " ", false, false);
    assert!(!checked(&app, id));
}

#[test]
fn toggle_is_a_windowed_focus_stop_in_both_directions() {
    let core = Mikui::new()
        .child(Button::new("Before").on_press(|| {}))
        .child(
            ScrollArea::windowed(80, std::num::NonZeroU32::new(32).unwrap(), |index| {
                Toggle::new().label(format!("Row {index}"))
            })
            .class("h-24"),
        )
        .child(Button::new("After").on_press(|| {}));
    let mut app = WgpuApp::with_app_tree(core, WgpuRendererRegistry::with_defaults());
    assert!(app.update_frame());
    assert!(app.apply_tab_press(false)); // Before
    assert!(app.apply_tab_press(false)); // ScrollArea
    let space = PhysicalKey::Code(KeyCode::Space);
    for _ in 0..80 {
        assert!(app.apply_tab_press(false));
        let id = app.focused_node.unwrap();
        assert!(!checked(&app, id));
        assert!(app.handle_activation_key(space, " ", true, false));
        assert!(app.handle_activation_key(space, " ", false, false));
        assert!(checked(&app, id));
    }
    assert!(app.apply_tab_press(false)); // After
    assert!(app.apply_tab_press(true)); // Last row rematerializes
    let id = app.focused_node.unwrap();
    assert!(app.handle_activation_key(space, " ", true, false));
    assert!(app.handle_activation_key(space, " ", false, false));
    assert_eq!(app.focused_node, Some(id));
}
