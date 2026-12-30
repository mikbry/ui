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
    let time = std::rc::Rc::new(std::cell::Cell::new(std::time::Duration::ZERO));
    let (start, read) = (std::time::Instant::now(), time.clone());
    app.clock = crate::app::Clock(Some(std::rc::Rc::new(move || start + read.get())));
    app.set_focused_node(None);
    app.rebuild_scene_from_tree();
    let idle = app.scene.primitives.clone();
    app.set_focused_node(Some(id));
    app.rebuild_scene_from_tree();
    // The ring fades in: read it once it has arrived.
    time.set(std::time::Duration::from_secs(1));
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

#[test]
fn a_press_anywhere_on_a_choice_card_toggles_its_control_once() {
    use mikui_core::components::{field::field_part, field::FieldControl, Checkbox, Field};
    use mikui_runtime::FieldSlot;
    let controls: [fn() -> FieldControl; 2] = [
        || mikui_core::components::Switch::new().into(),
        || Checkbox::new().into(),
    ];
    for (control, disabled) in controls
        .into_iter()
        .flat_map(|control| [(control, false), (control, true)])
    {
        let core = Mikui::new().child(
            Field::new("Title", control())
                .description("Description")
                .disabled(disabled)
                .choice_card(),
        );
        let mut app = WgpuApp::with_app_tree(core, WgpuRendererRegistry::with_defaults());
        assert!(app.update_frame());
        let (card, title, help, target) = {
            let core = app.core.as_ref().unwrap().borrow();
            let tree = core.tree();
            let card = tree.get(tree.root()).unwrap().children[0];
            let part = |slot| field_part(tree, card, slot).unwrap();
            (
                card,
                part(FieldSlot::Label),
                part(FieldSlot::Description),
                part(FieldSlot::Control),
            )
        };
        let rect = |app: &WgpuApp, id| {
            app.layouts
                .iter()
                .find(|layout| layout.node == id)
                .unwrap()
                .rect
        };
        let whole = rect(&app, card);
        let surface = crate::types::Point::new(whole.center().x, whole.origin.y + 2.0);
        let points = [
            rect(&app, title).center(),
            rect(&app, help).center(),
            surface,
            rect(&app, target).center(),
        ];
        let mut expected = false;
        for point in points {
            app.handle_mouse_press(point, std::time::Instant::now());
            app.handle_mouse_release(point);
            app.update_frame();
            expected ^= !disabled;
            let found = checked(&app, target);
            assert_eq!(found, expected, "disabled={disabled} at {point:?}");
        }
        if disabled {
            app.apply_tab_press(false);
            assert_ne!(app.focused_node, Some(target));
        }
    }
}

#[test]
fn a_press_on_the_caption_of_a_switch_field_toggles_once() {
    use mikui_core::components::{field::field_part, Field};
    use mikui_runtime::FieldSlot;
    let core = Mikui::new().child(Field::new("Title", mikui_core::components::Switch::new()));
    let mut app = WgpuApp::with_app_tree(core, WgpuRendererRegistry::with_defaults());
    assert!(app.update_frame());
    let (caption, target) = {
        let core = app.core.as_ref().unwrap().borrow();
        let tree = core.tree();
        let field = tree.get(tree.root()).unwrap().children[0];
        let part = |slot| field_part(tree, field, slot).unwrap();
        (part(FieldSlot::Label), part(FieldSlot::Control))
    };
    let point = app
        .layouts
        .iter()
        .find(|layout| layout.node == caption)
        .unwrap()
        .rect
        .center();
    for expected in [true, false] {
        app.handle_mouse_press(point, std::time::Instant::now());
        app.handle_mouse_release(point);
        app.update_frame();
        assert_eq!(checked(&app, target), expected);
    }
}

#[test]
fn accessibility_names_a_choice_card_by_its_title_and_links_its_description() {
    use mikui_core::components::{field::field_part, field::FieldControl, Checkbox, Field};
    use mikui_runtime::FieldSlot;
    let controls: [FieldControl; 2] = [
        mikui_core::components::Switch::new().into(),
        Checkbox::new().into(),
    ];
    for control in controls {
        let core = Mikui::new().child(
            Field::new("Title", control)
                .description("Description")
                .choice_card(),
        );
        let app = std::rc::Rc::new(std::cell::RefCell::new(WgpuApp::with_app_tree(
            core,
            WgpuRendererRegistry::with_defaults(),
        )));
        let (_, frame) = WgpuApp::update_owner_frame(
            &app,
            || {},
            || app.borrow_mut().set_surface_size(640, 480, 1.0),
        );
        let frame = frame.unwrap();
        let app = app.borrow();
        let core = app.core.as_ref().unwrap().borrow();
        let tree = core.tree();
        let card = tree.get(tree.root()).unwrap().children[0];
        let target = field_part(tree, card, FieldSlot::Control).unwrap();
        let access = super::native_accessibility_tree(tree, &frame, tree.root());
        let mut projection = mikui_a11y::native::NativeProjection::default();
        let native = projection
            .update(&access, "Card", None, |_| Default::default())
            .unwrap();
        let owner = native.iter().find(|n| n.source == Some(target)).unwrap();
        assert_eq!(owner.name.as_deref(), Some("Title"));
        let relations = native.field_relations(owner.id).unwrap();
        assert_eq!(relations.described_by.len(), 1);
        let description = native.get(relations.described_by[0]).unwrap();
        assert_eq!(description.name.as_deref(), Some("Description"));
        // The title names the control and is its visible text. As every Field,
        // the card is also a group with that name; nothing else repeats it.
        let titled: Vec<_> = native
            .iter()
            .filter(|n| n.name.as_deref() == Some("Title"))
            .map(|n| n.id)
            .collect();
        assert_eq!(titled.len(), 3, "{titled:?}");
        assert!(titled.contains(&owner.id));
        assert!(titled.contains(&relations.labelled_by.unwrap()));
        let group = native.iter().find(|n| n.source == Some(card)).unwrap();
        assert!(titled.contains(&group.id));
    }
}
