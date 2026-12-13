use super::layout::{ansi_matches, uncached_matches, work};
use super::*;
use crate::components::SelectableId;
use mikui_runtime::{diff_keyed, ButtonVariant, DiffOp, TextVariant};

fn addresses(output: &RetainedPresenter<Sink>, start: usize) -> Vec<u16> {
    let damage = patch(output, start);
    (1..=24)
        .filter(|row| damage.contains(&format!("\x1b[{row};1H")))
        .collect()
}

#[test]
fn live_keyed_insertion_reuses_survivors_and_dispatches_the_moved_selected_action() {
    let mut app = retained_app()
        .unwrap()
        .child(Text::new("Stationary prefix"))
        .child(Button::new("Mutate keyed rows"))
        .child(TextField::new("aé界"))
        .child(Button::new("Surviving action"));
    app.handle_resize((80, 24));
    let root = app.core.tree().root();
    let ids = app.core.tree().get(root).unwrap().children.clone();
    let action = app.core.tree_mut().actions_mut().register_remote();
    app.core.tree_mut().set_button_props(
        ids[1],
        "Mutate keyed rows",
        ButtonVariant::Primary,
        Some(action),
    );
    let calls = Rc::new(Cell::new(0));
    let callback = calls.clone();
    let mut keyed = vec![
        ("prefix", ids[0]),
        ("mutate", ids[1]),
        ("field", ids[2]),
        ("survivor", ids[3]),
    ];
    let mutations = Rc::new(Cell::new(0));
    let counter = mutations.clone();
    app.core
        .tree_mut()
        .actions_mut()
        .set_remote_hook(move |tree, fired| {
            assert_eq!(fired, action);
            let new: &[&str] = match counter.get() % 3 {
                0 => &["prefix", "text", "inserted", "mutate", "field", "survivor"],
                1 => &["prefix", "mutate", "field", "inserted", "survivor"],
                _ => &["prefix", "mutate", "field", "survivor"],
            };
            let mut nodes: std::collections::HashMap<_, _> = keyed.iter().copied().collect();
            for op in diff_keyed(&keyed, new, |_, _| false) {
                match op {
                    DiffOp::Insert { key, .. } => {
                        let node = if key == "text" {
                            tree.push_text(root, "Inserted text", TextVariant::Body, "")
                                .unwrap()
                        } else {
                            assert_eq!(key, "inserted");
                            let callback = callback.clone();
                            let inserted_action = tree
                                .actions_mut()
                                .register_local(move |_| callback.set(callback.get() + 1));
                            tree.push_button(
                                root,
                                "Inserted action",
                                ButtonVariant::Primary,
                                "",
                                Some(inserted_action),
                            )
                            .unwrap()
                        };
                        nodes.insert(key, node);
                    }
                    DiffOp::Remove { key, node } => {
                        tree.remove_node(node).unwrap();
                        nodes.remove(key);
                    }
                    DiffOp::Move { .. } => {}
                    DiffOp::Update { .. } => unreachable!(),
                }
            }
            keyed = new.iter().map(|key| (*key, nodes[key])).collect();
            let order: Vec<_> = keyed.iter().map(|(_, id)| *id).collect();
            tree.reorder_children(root, &order);
            assert_eq!(tree.get(root).unwrap().children, order);
            counter.set(counter.get() + 1);
        });
    app.build_layout();
    let selected = app.core.tree().get(ids[1]).unwrap().clone();
    let registrations = app.core.tree().actions().len();
    let mut cached = RetainedPresenter::new(Sink::default());
    let mut fresh = RetainedPresenter::new(Sink::default());
    ansi_matches(&mut app, &mut cached, &mut fresh);
    let start = cached.get_ref().bytes.len();
    app.handle_enter();
    work(&app, 2, 4, 0);
    assert_eq!(mutations.get(), 1);
    assert_eq!(app.app.selected_index(), 1);
    assert_eq!(app.selectables[1].id(), SelectableId::Node(ids[1]));
    assert_eq!(app.core.tree().get(ids[1]).unwrap(), &selected);
    assert_eq!(app.core.tree().actions().len(), registrations + 1);
    uncached_matches(&mut app);
    ansi_matches(&mut app, &mut cached, &mut fresh);
    assert_eq!(addresses(&cached, start), [5, 6, 7, 8, 9, 10, 13]);
    let damage = patch(&cached, start);
    assert!(damage.contains("Inserted text") && damage.contains("Inserted action"));
    assert!(damage.contains("Mutate keyed rows") && damage.contains("Quit"));
    assert!(!damage.contains("Stationary prefix") && !damage.contains("\x1b[2J"));
    let end = cached.get_ref().bytes.len();
    let flushes = cached.get_ref().flushes;
    app.build_layout();
    work(&app, 0, 6, 0);
    ansi_matches(&mut app, &mut cached, &mut fresh);
    assert_eq!(
        (cached.get_ref().bytes.len(), cached.get_ref().flushes),
        (end, flushes)
    );
    // The second Enter must fire the same action at its new selectable index.
    app.handle_enter();
    work(&app, 0, 5, 0);
    assert_eq!(mutations.get(), 2);
    assert_eq!(
        app.selectables[app.app.selected_index()].id(),
        SelectableId::Node(ids[1])
    );
    uncached_matches(&mut app);
    ansi_matches(&mut app, &mut cached, &mut fresh);
    assert_eq!(addresses(&cached, end), [5, 6, 8, 9, 10, 11, 13]);
    app.app.set_selected_index(2);
    app.handle_enter();
    assert_eq!(
        calls.get(),
        1,
        "inserted action survives the remove/reorder"
    );
    work(&app, 0, 5, 0);
    let inserted = app.selectables[2].id();
    let retired_action = app.selectables[2].on_activate().unwrap();
    app.app.set_selected_index(0);
    app.handle_enter();
    work(&app, 0, 4, 0);
    assert_eq!(mutations.get(), 3);
    assert!(!app.core.tree().actions().contains(retired_action));
    assert!(app.selectables.iter().all(|s| s.id() != inserted));
    uncached_matches(&mut app);
    ansi_matches(&mut app, &mut cached, &mut fresh);
    app.handle_enter();
    work(&app, 2, 4, 0);
    assert_eq!(mutations.get(), 4);
    assert_ne!(app.selectables[0].id(), inserted);
    assert_ne!(app.selectables[0].on_activate().unwrap(), retired_action);
    assert_eq!(
        app.selectables[app.app.selected_index()].id(),
        SelectableId::Node(ids[1])
    );
    assert_eq!(app.core.tree().get(ids[1]).unwrap(), &selected);
    app.app.set_selected_index(0);
    app.handle_enter();
    assert_eq!(calls.get(), 2);
    uncached_matches(&mut app);
    ansi_matches(&mut app, &mut cached, &mut fresh);
}

#[test]
fn insertion_at_each_position_preserves_active_unicode_editing_and_generational_selection() {
    // Beginning, middle and append, with both ordinary rows and new fields.
    for at in 0..=3 {
        for field in [false, true] {
            let mut app = retained_app()
                .unwrap()
                .child(Button::new("before"))
                .child(TextField::new("aé界"))
                .child(Button::new("after"));
            app.handle_resize((80, 24));
            let root = app.core.tree().root();
            let ids = app.core.tree().get(root).unwrap().children.clone();
            app.app.set_selected_index(1);
            app.handle_enter();
            app.apply_text_field_editing_key(KeyEvent::new(KeyCode::Left, KeyModifiers::SHIFT));
            app.core.tree_mut().focus_text_field(ids[1]);
            let original = app.core.tree().get(ids[1]).unwrap().clone();
            let mut cached = RetainedPresenter::new(Sink::default());
            let mut fresh = RetainedPresenter::new(Sink::default());
            ansi_matches(&mut app, &mut cached, &mut fresh);
            let inserted = if field {
                app.core
                    .tree_mut()
                    .push_text_field(root, "new field", "", "", false, false, None)
                    .unwrap()
            } else {
                app.core
                    .tree_mut()
                    .push_text(
                        root,
                        "e\u{301}👩‍💻\u{1b}new",
                        TextVariant::Body,
                        "text-destructive",
                    )
                    .unwrap()
            };
            let mut order = ids.clone();
            order.insert(at, inserted);
            app.core.tree_mut().reorder_children(root, &order);
            // Cache correctness must not depend on pending dirty flags.
            app.core.tree_mut().clear_dirty();
            app.build_layout();
            work(&app, 1, 3, 0);
            assert!(app.editing);
            assert_eq!(
                app.selectables[app.app.selected_index()].id(),
                SelectableId::Node(ids[1])
            );
            assert_eq!(app.core.tree().focused_text_field(), Some(ids[1]));
            assert_eq!(app.core.tree().get(ids[1]).unwrap(), &original);
            uncached_matches(&mut app);
            ansi_matches(&mut app, &mut cached, &mut fresh);
            // Insert/remove/reorder interleaving must keep the backward selection.
            app.core.tree_mut().remove_node(ids[0]).unwrap();
            order.retain(|id| *id != ids[0]);
            order.reverse();
            app.core.tree_mut().reorder_children(root, &order);
            app.build_layout();
            work(&app, 0, 3, 0);
            assert!(app.editing);
            assert_eq!(
                app.selectables[app.app.selected_index()].id(),
                SelectableId::Node(ids[1])
            );
            assert_eq!(app.core.tree().get(ids[1]).unwrap(), &original);
            uncached_matches(&mut app);
            ansi_matches(&mut app, &mut cached, &mut fresh);
            app.apply_text_field_editing_key(KeyEvent::new(KeyCode::Char('λ'), KeyModifiers::NONE));
            work(&app, 1, 2, 0);
            assert_eq!(app.text_field_props(ids[1]).unwrap().value, "aéλ");
            assert_eq!(app.core.tree().focused_text_field(), Some(ids[1]));
            uncached_matches(&mut app);
            ansi_matches(&mut app, &mut cached, &mut fresh);
            // Selected field removal and slot reuse cannot transfer editing.
            app.core.tree_mut().remove_node(ids[1]).unwrap();
            let replacement = app
                .core
                .tree_mut()
                .push_text_field(root, "replacement", "", "", false, false, None)
                .unwrap();
            assert_eq!(replacement.index(), ids[1].index());
            assert_ne!(replacement, ids[1]);
            assert!(!app
                .core
                .tree_mut()
                .set_text_field_value(ids[1], "stale", 0, None));
            app.build_layout();
            work(&app, 1, 2, 0);
            assert!(!app.editing);
            assert_eq!(app.core.tree().focused_text_field(), None);
            uncached_matches(&mut app);
            ansi_matches(&mut app, &mut cached, &mut fresh);
        }
    }
}

#[test]
fn inserted_rows_retry_in_full_after_write_or_flush_errors_even_when_returning_to_acknowledged_order(
) {
    for flush in [false, true] {
        for revert in [false, true] {
            let mut app = retained_app()
                .unwrap()
                .child(Button::new("stationary"))
                .child(TextField::new("aé界"));
            app.handle_resize((80, 24));
            let root = app.core.tree().root();
            let ids = app.core.tree().get(root).unwrap().children.clone();
            app.app.set_selected_index(1);
            app.handle_enter();
            app.apply_text_field_editing_key(KeyEvent::new(KeyCode::Left, KeyModifiers::SHIFT));
            let sink = Sink::default();
            let fail_write = sink.fail_write.clone();
            let fail_flush = sink.fail_flush.clone();
            let mut output = RetainedPresenter::new(sink);
            app.render_retained(&mut output, (80, 24)).unwrap();
            let inserted = app
                .core
                .tree_mut()
                .push_button(root, "inserted", ButtonVariant::Primary, "", None)
                .unwrap();
            app.core
                .tree_mut()
                .reorder_children(root, &[ids[0], inserted, ids[1]]);
            app.build_layout();
            work(&app, 1, 2, 0);
            fail_write.set(!flush);
            fail_flush.set(flush);
            assert!(app.render_retained(&mut output, (80, 24)).is_err());
            fail_flush.set(false);
            if revert {
                app.core.tree_mut().remove_node(inserted).unwrap();
            }
            app.build_layout();
            work(&app, 0, if revert { 2 } else { 3 }, 0);
            assert!(app.editing);
            assert_eq!(
                app.selectables[app.app.selected_index()].id(),
                SelectableId::Node(ids[1])
            );
            let start = output.get_ref().bytes.len();
            app.render_retained(&mut output, (80, 24)).unwrap();
            let mut fresh = RetainedPresenter::new(Sink::default());
            app.render_retained(&mut fresh, (80, 24)).unwrap();
            assert!(patch(&output, start).contains("\x1b[2J"));
            assert_eq!(&output.get_ref().bytes[start..], fresh.get_ref().bytes);
            let end = output.get_ref().bytes.len();
            let flushes = output.get_ref().flushes;
            assert_eq!(app.render_retained(&mut output, (80, 24)).unwrap(), 0);
            assert_eq!(
                (output.get_ref().bytes.len(), output.get_ref().flushes),
                (end, flushes)
            );
            for size in [(15, 8), (0, 0), (80, 24)] {
                app.handle_resize(size);
                work(&app, if revert { 2 } else { 3 }, 0, 0);
                assert!(!app.editing, "keep the established resize contract");
                assert_eq!(
                    app.selectables[app.app.selected_index()].id(),
                    SelectableId::Node(ids[1])
                );
                uncached_matches(&mut app);
                let start = output.get_ref().bytes.len();
                let flushes = output.get_ref().flushes;
                app.render_retained(&mut output, size).unwrap();
                if size == (0, 0) {
                    assert_eq!(
                        (output.get_ref().bytes.len(), output.get_ref().flushes),
                        (start, flushes)
                    );
                } else {
                    assert!(patch(&output, start).contains("\x1b[2J"));
                }
                let end = output.get_ref().bytes.len();
                assert_eq!(app.render_retained(&mut output, size).unwrap(), 0);
                assert_eq!(output.get_ref().bytes.len(), end);
            }
        }
    }
}

#[test]
fn insertion_into_empty_flat_tree_and_unsupported_hidden_shapes_use_existing_paths() {
    let mut app = retained_app().unwrap();
    app.handle_resize((80, 24));
    let root = app.core.tree().root();
    let field = app
        .core
        .tree_mut()
        .push_text_field(root, "aé界", "", "", false, false, None)
        .unwrap();
    app.build_layout();
    work(&app, 1, 0, 0);
    assert!(!app.editing);
    assert_eq!(app.selectables[0].id(), SelectableId::Node(field));
    let mut cached = RetainedPresenter::new(Sink::default());
    let mut fresh = RetainedPresenter::new(Sink::default());
    ansi_matches(&mut app, &mut cached, &mut fresh);
    for shape in ["view", "scroll", "custom", "nested"] {
        let tree = app.core.tree_mut();
        let unsupported = match shape {
            "view" => tree.push_view(root, "hidden").unwrap(),
            "scroll" => tree.push_scroll_area(root, "hidden").unwrap(),
            "custom" => tree
                .push_custom(root, "unsupported", serde_json::json!({}), "hidden")
                .unwrap(),
            _ => tree
                .push_text(field, "nested", TextVariant::Body, "hidden")
                .unwrap(),
        };
        app.build_layout();
        work(&app, 0, 0, 1);
        uncached_matches(&mut app);
        ansi_matches(&mut app, &mut cached, &mut fresh);
        app.core.tree_mut().remove_node(unsupported).unwrap();
        app.build_layout();
        work(&app, 1, 0, 0);
        uncached_matches(&mut app);
        ansi_matches(&mut app, &mut cached, &mut fresh);
    }
}
