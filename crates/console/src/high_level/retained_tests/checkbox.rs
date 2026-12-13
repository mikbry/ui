use super::layout::{ansi_matches, uncached_matches, work};
use super::*;
use crate::components::SelectableId;
use mikui_core::components::Checkbox;
use mikui_runtime::{NodeId, TextVariant};
use std::cell::RefCell;

fn props(app: &Mikui, id: NodeId) -> serde_json::Value {
    let NodeKind::Custom { props, .. } = &app.core.tree().get(id).unwrap().kind else {
        panic!("expected checkbox");
    };
    props.clone()
}

#[test]
fn checkbox_live_mixed_checked_disabled_and_callback_updates_reuse_siblings() {
    let seen = Rc::new(RefCell::new(Vec::new()));
    let callback = seen.clone();
    let mut app = retained_app()
        .unwrap()
        .child(Button::new("before"))
        .child(
            Checkbox::new()
                .indeterminate(true)
                .on_change(move |v| callback.borrow_mut().push(v)),
        )
        .child(Checkbox::new().checked(true))
        .child(TextField::new("aé界"))
        .child(Text::new("stationary"));
    app.handle_resize((80, 24));
    work(&app, 5, 0, 0);
    let root = app.core.tree().root();
    let ids = app.core.tree().get(root).unwrap().children.clone();
    app.app.set_selected_index(1);
    let mut cached = RetainedPresenter::new(Sink::default());
    let mut fresh = RetainedPresenter::new(Sink::default());
    ansi_matches(&mut app, &mut cached, &mut fresh);
    let initial_bytes = cached.get_ref().bytes.len();
    // Checkbox Enter is intentionally inert; Space uses activate_selected.
    app.handle_enter();
    ansi_matches(&mut app, &mut cached, &mut fresh);
    assert_eq!(cached.get_ref().bytes.len(), initial_bytes);
    for checked in [true, false] {
        let start = cached.get_ref().bytes.len();
        app.activate_selected();
        work(&app, 1, 4, 0);
        assert_eq!(props(&app, ids[1])["checked"], checked);
        assert_eq!(props(&app, ids[1])["indeterminate"], false);
        assert_eq!(app.selectables[1].id(), SelectableId::Node(ids[1]));
        uncached_matches(&mut app);
        ansi_matches(&mut app, &mut cached, &mut fresh);
        let damage = patch(&cached, start);
        assert!(damage.contains("\x1b[4;1H"));
        assert_eq!(damage.matches(";1H").count(), 1);
        assert!(!damage.contains("stationary") && !damage.contains("\x1b[2J"));
        assert!(damage.len() < initial_bytes);
    }
    assert_eq!(*seen.borrow(), [true, false]);
    // Complete props, including callback identities, participate in equality.
    let replacement_calls = Rc::new(Cell::new(0));
    let callback = replacement_calls.clone();
    let action = app
        .core
        .tree_mut()
        .actions_mut()
        .register_local(move |_| callback.set(callback.get() + 1));
    let mut next = props(&app, ids[1]);
    next["on_check_action"] = serde_json::to_value(action).unwrap();
    next["disabled"] = true.into();
    assert!(app.core.tree_mut().set_custom_props(ids[1], &next));
    app.core.tree_mut().clear_dirty();
    app.build_layout();
    work(&app, 1, 4, 0);
    uncached_matches(&mut app);
    ansi_matches(&mut app, &mut cached, &mut fresh);
    let end = (cached.get_ref().bytes.len(), cached.get_ref().flushes);
    app.activate_selected();
    app.build_layout();
    work(&app, 0, 5, 0);
    assert_eq!(props(&app, ids[1]), next);
    ansi_matches(&mut app, &mut cached, &mut fresh);
    assert_eq!(
        (cached.get_ref().bytes.len(), cached.get_ref().flushes),
        end
    );
    next["disabled"] = false.into();
    app.core.tree_mut().set_custom_props(ids[1], &next);
    app.build_layout();
    app.activate_selected();
    work(&app, 1, 4, 0);
    assert_eq!(replacement_calls.get(), 1);
    assert_eq!(*seen.borrow(), [true, false]);
    uncached_matches(&mut app);
    ansi_matches(&mut app, &mut cached, &mut fresh);
    // A cached sibling without callbacks must still rebuild on Space.
    app.app.set_selected_index(2);
    app.activate_selected();
    work(&app, 1, 4, 0);
    assert_eq!(props(&app, ids[2])["checked"], false);
    uncached_matches(&mut app);
    ansi_matches(&mut app, &mut cached, &mut fresh);
}

#[test]
fn checkbox_props_and_keyed_moves_preserve_active_unicode_focus_and_generations() {
    let mut app = retained_app()
        .unwrap()
        .child(Checkbox::new())
        .child(TextField::new("aé界"))
        .child(Checkbox::new().checked(true))
        .child(Text::new("stationary"));
    app.handle_resize((80, 24));
    let root = app.core.tree().root();
    let ids = app.core.tree().get(root).unwrap().children.clone();
    app.app.set_selected_index(1);
    app.handle_enter();
    app.apply_text_field_editing_key(KeyEvent::new(KeyCode::Left, KeyModifiers::SHIFT));
    app.core.tree_mut().focus_text_field(ids[1]);
    let field = app.core.tree().get(ids[1]).unwrap().clone();
    let mut cached = RetainedPresenter::new(Sink::default());
    let mut fresh = RetainedPresenter::new(Sink::default());
    ansi_matches(&mut app, &mut cached, &mut fresh);
    for checked in [false, true] {
        for mixed in [false, true] {
            for disabled in [false, true] {
                let mut next = props(&app, ids[0]);
                next["checked"] = checked.into();
                next["indeterminate"] = mixed.into();
                next["disabled"] = disabled.into();
                let changed = app.core.tree_mut().set_custom_props(ids[0], &next);
                app.core.tree_mut().clear_dirty();
                app.build_layout();
                work(&app, usize::from(changed), 4 - usize::from(changed), 0);
                let order = if disabled {
                    [ids[1], ids[2], ids[0], ids[3]]
                } else {
                    [ids[2], ids[0], ids[1], ids[3]]
                };
                app.core.tree_mut().reorder_children(root, &order);
                app.build_layout();
                work(&app, 0, 4, 0);
                assert!(app.editing);
                assert_eq!(
                    app.selectables[app.app.selected_index()].id(),
                    SelectableId::Node(ids[1])
                );
                assert_eq!(app.core.tree().focused_text_field(), Some(ids[1]));
                assert_eq!(app.core.tree().get(ids[1]).unwrap(), &field);
                uncached_matches(&mut app);
                ansi_matches(&mut app, &mut cached, &mut fresh);
            }
        }
    }
    app.apply_text_field_editing_key(KeyEvent::new(KeyCode::Char('λ'), KeyModifiers::NONE));
    assert_eq!(app.text_field_props(ids[1]).unwrap().value, "aéλ");
    work(&app, 1, 3, 0);
    uncached_matches(&mut app);
    ansi_matches(&mut app, &mut cached, &mut fresh);
    app.stop_editing();
    app.app.set_selected_index(
        app.selectables
            .iter()
            .position(|s| s.id() == SelectableId::Node(ids[2]))
            .unwrap(),
    );
    app.core.tree_mut().remove_node(ids[2]).unwrap();
    let replacement = app
        .core
        .tree_mut()
        .push_custom(
            root,
            "checkbox",
            serde_json::json!({"indeterminate": true}),
            "",
        )
        .unwrap();
    assert_eq!(replacement.index(), ids[2].index());
    assert_ne!(replacement, ids[2]);
    assert!(!app
        .core
        .tree_mut()
        .set_custom_props(ids[2], &serde_json::json!({"checked": true})));
    app.build_layout();
    work(&app, 1, 3, 0);
    assert!(app
        .selectables
        .iter()
        .all(|s| s.id() != SelectableId::Node(ids[2])));
    uncached_matches(&mut app);
    ansi_matches(&mut app, &mut cached, &mut fresh);
}

#[test]
fn checkbox_hidden_nested_and_unsupported_scopes_fall_back_and_recover() {
    let mut app = retained_app()
        .unwrap()
        .child(Checkbox::new())
        .child(Text::new("stationary"));
    app.handle_resize((80, 24));
    let root = app.core.tree().root();
    let checkbox = app.core.tree().get(root).unwrap().children[0];
    let mut cached = RetainedPresenter::new(Sink::default());
    let mut fresh = RetainedPresenter::new(Sink::default());
    for class in ["hidden", "opacity-50", ""] {
        app.core.tree_mut().set_class(checkbox, class).unwrap();
        app.build_layout();
        work(&app, 1, 1, 0);
        uncached_matches(&mut app);
        ansi_matches(&mut app, &mut cached, &mut fresh);
    }
    for shape in ["nested", "view", "scroll", "custom"] {
        let tree = app.core.tree_mut();
        let unsupported = match shape {
            "nested" => tree
                .push_text(checkbox, "nested", TextVariant::Body, "hidden")
                .unwrap(),
            "view" => tree.push_view(root, "hidden").unwrap(),
            "scroll" => tree.push_scroll_area(root, "hidden").unwrap(),
            _ => tree
                .push_custom(root, "unsupported", serde_json::json!({}), "hidden")
                .unwrap(),
        };
        app.build_layout();
        work(&app, 0, 0, 1);
        uncached_matches(&mut app);
        ansi_matches(&mut app, &mut cached, &mut fresh);
        app.core.tree_mut().remove_node(unsupported).unwrap();
        app.build_layout();
        work(&app, 2, 0, 0);
        uncached_matches(&mut app);
        ansi_matches(&mut app, &mut cached, &mut fresh);
    }
}

#[test]
fn checkbox_output_failure_retries_full_and_resize_keeps_live_state() {
    for flush in [false, true] {
        for revert in [false, true] {
            let mut app = retained_app()
                .unwrap()
                .child(Checkbox::new().indeterminate(true))
                .child(TextField::new("aé界"))
                .child(Text::new("stationary"));
            app.handle_resize((80, 24));
            let sink = Sink::default();
            let fail_write = sink.fail_write.clone();
            let fail_flush = sink.fail_flush.clone();
            let mut output = RetainedPresenter::new(sink);
            app.render_retained(&mut output, (80, 24)).unwrap();
            let id = app.selectables[0].id();
            let SelectableId::Node(node) = id else {
                panic!("expected node")
            };
            let original = props(&app, node);
            app.activate_selected();
            work(&app, 1, 2, 0);
            fail_write.set(!flush);
            fail_flush.set(flush);
            assert!(app.render_retained(&mut output, (80, 24)).is_err());
            fail_flush.set(false);
            if revert {
                app.core.tree_mut().set_custom_props(node, &original);
                app.build_layout();
            }
            let expected = props(&app, node);
            uncached_matches(&mut app);
            let start = output.get_ref().bytes.len();
            app.render_retained(&mut output, (80, 24)).unwrap();
            let mut fresh = RetainedPresenter::new(Sink::default());
            app.render_retained(&mut fresh, (80, 24)).unwrap();
            assert!(patch(&output, start).contains("\x1b[2J"));
            assert_eq!(&output.get_ref().bytes[start..], fresh.get_ref().bytes);
            for size in [(32, 12), (0, 0), (80, 24)] {
                app.handle_resize(size);
                work(&app, 3, 0, 0);
                assert_eq!(app.selectables[app.app.selected_index()].id(), id);
                assert_eq!(props(&app, node), expected);
                uncached_matches(&mut app);
                let start = output.get_ref().bytes.len();
                app.render_retained(&mut output, size).unwrap();
                if size == (0, 0) {
                    assert_eq!(start, output.get_ref().bytes.len());
                } else {
                    assert!(patch(&output, start).contains("\x1b[2J"));
                }
                let end = (output.get_ref().bytes.len(), output.get_ref().flushes);
                assert_eq!(app.render_retained(&mut output, size).unwrap(), 0);
                assert_eq!(
                    (output.get_ref().bytes.len(), output.get_ref().flushes),
                    end
                );
            }
        }
    }
}
