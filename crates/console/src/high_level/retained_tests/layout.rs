use super::*;
use crate::components::retained_layout::Work;
use mikui_core::components::{RadioGroup, SegmentedSelect, Select};
use mikui_runtime::{diff_keyed, DiffOp, TextVariant};

// Keep independent output histories: compare the complete ANSI byte stream,
// including clear commands, clipping, style resets and unchanged-frame I/O.
pub(super) fn ansi_matches(
    app: &mut Mikui,
    cached: &mut RetainedPresenter<Sink>,
    fresh: &mut RetainedPresenter<Sink>,
) {
    let size = app.app.last_terminal_size();
    let changed = app.render_retained(cached, size).unwrap();
    let (layout, selectables, _) = build_layout_for_height(
        app.core.tree_mut(),
        app.app.scroll_pages(),
        size.1,
        usize::from(size.0),
        None,
    );
    let old_layout = std::mem::replace(&mut app.layout, layout);
    let old_selectables = std::mem::replace(&mut app.selectables, selectables);
    assert_eq!(changed, app.render_retained(fresh, size).unwrap());
    assert_eq!(cached.get_ref().bytes, fresh.get_ref().bytes);
    assert_eq!(cached.get_ref().flushes, fresh.get_ref().flushes);
    app.layout = old_layout;
    app.selectables = old_selectables;
}

/// The control of a row: a real Select's trigger is inside its wrapper.
fn control(tree: &mikui_runtime::AppTree, id: mikui_runtime::NodeId) -> mikui_runtime::NodeId {
    match &tree.get(id).unwrap().kind {
        NodeKind::View(_) => tree.get(id).unwrap().children[0],
        _ => id,
    }
}

#[test]
fn picker_keyed_permutations_preserve_selection_nodes_and_registered_actions() {
    let calls = Rc::new(Cell::new(0));
    let a = calls.clone();
    let b = calls.clone();
    let c = calls.clone();
    let mut app = retained_app()
        .unwrap()
        .child(
            Select::new()
                .option("aé界")
                .option("second")
                .selected(0)
                .on_change(move |i| a.set(a.get() + i + 1)),
        )
        .child(
            RadioGroup::new()
                .option("radio A")
                .option("radio B")
                .selected(0)
                .on_change(move |i| b.set(b.get() + i + 1)),
        )
        .child(
            SegmentedSelect::new()
                .option("segment A")
                .option("segment B")
                .on_change(move |i| c.set(c.get() + i + 1)),
        )
        .child(TextField::new("aé界"))
        .child(Text::new("stationary"));
    app.handle_resize((80, 24));
    work(&app, 5, 0, 0);
    let root = app.core.tree().root();
    let ids = app.core.tree().get(root).unwrap().children.clone();
    let controls: Vec<_> = ids.iter().map(|&id| control(app.core.tree(), id)).collect();
    let nodes: Vec<_> = controls
        .iter()
        .map(|id| app.core.tree().get(*id).unwrap().clone())
        .collect();
    let registrations = app.core.tree().actions().len();
    let mut cached = RetainedPresenter::new(Sink::default());
    let mut fresh = RetainedPresenter::new(Sink::default());
    ansi_matches(&mut app, &mut cached, &mut fresh);
    // All 24 permutations, with each picker and the editing field selected.
    for selected in &ids[..4] {
        app.app.set_selected_index(
            app.selectables
                .iter()
                .position(|s| {
                    let selected = control(app.core.tree(), *selected);
                    s.id() == crate::components::SelectableId::Node(selected)
                })
                .unwrap(),
        );
        let identity = app.selectables[app.app.selected_index()].id();
        if *selected == ids[3] {
            app.handle_enter();
            app.apply_text_field_editing_key(KeyEvent::new(KeyCode::Left, KeyModifiers::SHIFT));
            app.core.tree_mut().focus_text_field(*selected);
        }
        let field = app.core.tree().get(ids[3]).unwrap().clone();
        for a in 0..4 {
            for b in 0..4 {
                for c in 0..4 {
                    for d in 0..4 {
                        if [a, b, c, d]
                            .iter()
                            .copied()
                            .collect::<std::collections::HashSet<_>>()
                            .len()
                            != 4
                        {
                            continue;
                        }
                        let order = [ids[a], ids[b], ids[c], ids[d], ids[4]];
                        app.core.tree_mut().reorder_children(root, &order);
                        app.build_layout();
                        work(&app, 0, 5, 0);
                        assert_eq!(app.selectables[app.app.selected_index()].id(), identity);
                        assert_eq!(app.core.tree().actions().len(), registrations);
                        for (id, node) in controls[..3].iter().zip(&nodes) {
                            assert_eq!(app.core.tree().get(*id).unwrap(), node);
                            if let NodeKind::Custom { props, .. } = &node.kind {
                                for action in props["option_actions"].as_array().unwrap() {
                                    let action: mikui_runtime::ActionId =
                                        serde_json::from_value(action.clone()).unwrap();
                                    assert!(app.core.tree().actions().contains(action));
                                }
                            }
                        }
                        assert_eq!(app.core.tree().get(ids[3]).unwrap(), &field);
                        if *selected == ids[3] {
                            assert!(app.editing);
                            assert_eq!(app.core.tree().focused_text_field(), Some(ids[3]));
                        }
                        uncached_matches(&mut app);
                        ansi_matches(&mut app, &mut cached, &mut fresh);
                        let bytes = cached.get_ref().bytes.len();
                        ansi_matches(&mut app, &mut cached, &mut fresh);
                        assert_eq!(cached.get_ref().bytes.len(), bytes);
                    }
                }
            }
        }
        app.stop_editing();
    }
    // Actions still resolve by stable node and live option registrations,
    // after their row indices have moved many times.
    for id in &controls[..3] {
        app.app.set_selected_index(
            app.selectables
                .iter()
                .position(|s| s.id() == crate::components::SelectableId::Node(*id))
                .unwrap(),
        );
        app.adjust_selected(true);
        work(&app, 1, 4, 0);
        uncached_matches(&mut app);
        ansi_matches(&mut app, &mut cached, &mut fresh);
    }
    assert_eq!(calls.get(), 6);
}

#[test]
fn picker_props_registration_visibility_and_invalid_orders_do_not_reuse_stale_rows() {
    let mut app = retained_app()
        .unwrap()
        .child(Select::new().option("first").option("second").selected(0))
        .child(RadioGroup::new().option("radio"))
        .child(SegmentedSelect::new().option("segment"))
        .child(Text::new("stationary"));
    app.handle_resize((80, 24));
    let root = app.core.tree().root();
    let ids = app.core.tree().get(root).unwrap().children.clone();
    let mut cached = RetainedPresenter::new(Sink::default());
    let mut fresh = RetainedPresenter::new(Sink::default());
    ansi_matches(&mut app, &mut cached, &mut fresh);
    for order in [
        vec![ids[0]; 4],
        vec![ids[0]],
        vec![root, ids[1], ids[2], ids[3]],
    ] {
        assert!(!app.core.tree_mut().reorder_children(root, &order));
        app.build_layout();
        work(&app, 0, 4, 0);
        let bytes = cached.get_ref().bytes.len();
        ansi_matches(&mut app, &mut cached, &mut fresh);
        assert_eq!(cached.get_ref().bytes.len(), bytes);
    }
    let fired = Rc::new(Cell::new(0));
    let callback = fired.clone();
    let action = app
        .core
        .tree_mut()
        .actions_mut()
        .register_local(move |_| callback.set(callback.get() + 1));
    let trigger = control(app.core.tree(), ids[0]);
    let mut props = match &app.core.tree().get(trigger).unwrap().kind {
        NodeKind::Custom { props, .. } => props.clone(),
        _ => unreachable!(),
    };
    props["option_actions"] = serde_json::json!([null, action]);
    app.core.tree_mut().set_custom_props(trigger, &props);
    app.core.tree_mut().clear_dirty();
    app.build_layout();
    work(&app, 1, 3, 0);
    let bytes = cached.get_ref().bytes.len();
    ansi_matches(&mut app, &mut cached, &mut fresh);
    assert_eq!(cached.get_ref().bytes.len(), bytes);
    props["options"] = serde_json::json!(["changed\u{1b}界", "e\u{301}second"]);
    props["disabled"] = true.into();
    app.core.tree_mut().set_custom_props(trigger, &props);
    app.core.tree_mut().set_class(ids[1], "hidden").unwrap();
    app.core.tree_mut().set_opacity(ids[2], 0.5);
    app.core.tree_mut().clear_dirty();
    app.build_layout();
    work(&app, 3, 1, 0);
    app.adjust_selected(true);
    assert_eq!(fired.get(), 0);
    ansi_matches(&mut app, &mut cached, &mut fresh);
    props["disabled"] = false.into();
    app.core.tree_mut().set_custom_props(trigger, &props);
    app.build_layout();
    app.adjust_selected(true);
    assert_eq!(fired.get(), 1);
    work(&app, 1, 3, 0);
    app.core
        .tree_mut()
        .set_class(root, "bg-primary text-destructive")
        .unwrap();
    app.core.tree_mut().set_opacity(root, 0.5);
    app.build_layout();
    work(&app, 4, 0, 0);
    for size in [(15, 8), (1, 1), (0, 0), (80, 24)] {
        app.handle_resize(size);
        work(&app, 4, 0, 0);
        uncached_matches(&mut app);
        ansi_matches(&mut app, &mut cached, &mut fresh);
    }
    // Unsupported nodes and children under even a hidden picker must keep
    // using the full walker; returning to eligibility starts a fresh cache.
    let child = app
        .core
        .tree_mut()
        .push_text(ids[1], "nested", TextVariant::Body, "")
        .unwrap();
    app.build_layout();
    work(&app, 0, 0, 1);
    uncached_matches(&mut app);
    app.core.tree_mut().remove_node(child).unwrap();
    app.build_layout();
    work(&app, 4, 0, 0);
    let removed = ids[0];
    app.core.tree_mut().remove_node(removed).unwrap();
    let replacement = app
        .core
        .tree_mut()
        .push_custom(root, "select", props, "")
        .unwrap();
    assert_ne!(replacement, removed);
    app.build_layout();
    work(&app, 1, 3, 0);
    uncached_matches(&mut app);
    ansi_matches(&mut app, &mut cached, &mut fresh);
    assert!(!app.core.tree_mut().reorder_children(root, &ids));
    app.build_layout();
    work(&app, 0, 4, 0);
    let bytes = cached.get_ref().bytes.len();
    ansi_matches(&mut app, &mut cached, &mut fresh);
    assert_eq!(cached.get_ref().bytes.len(), bytes);
}

#[test]
fn moved_picker_rows_retry_output_failures_without_acknowledging_partial_frames() {
    for flush in [false, true] {
        let mut app = retained_app()
            .unwrap()
            .child(Select::new().option("select"))
            .child(SegmentedSelect::new().option("segment"))
            .child(Text::new("stationary"));
        app.handle_resize((80, 24));
        let root = app.core.tree().root();
        let ids = app.core.tree().get(root).unwrap().children.clone();
        let selected = app.selectables[0].id();
        let sink = Sink::default();
        let fail_write = sink.fail_write.clone();
        let fail_flush = sink.fail_flush.clone();
        let mut output = RetainedPresenter::new(sink);
        app.render_retained(&mut output, (80, 24)).unwrap();
        let before = output.get_ref().bytes.len();
        assert!(app
            .core
            .tree_mut()
            .reorder_children(root, &[ids[1], ids[0], ids[2]]));
        app.build_layout();
        work(&app, 0, 3, 0);
        assert_eq!(app.selectables[app.app.selected_index()].id(), selected);
        assert_eq!(app.render_retained(&mut output, (80, 24)).unwrap(), 2);
        assert!(!patch(&output, before).contains("stationary"));
        assert!(!patch(&output, before).contains("\x1b[2J"));
        // Force a failed move back; then retry either the pending frame
        // or the last acknowledged order. Both require a complete paint.
        for acknowledged in [false, true] {
            assert!(app.core.tree_mut().reorder_children(root, &ids));
            app.build_layout();
            fail_write.set(!flush);
            fail_flush.set(flush);
            assert!(app.render_retained(&mut output, (80, 24)).is_err());
            fail_flush.set(false);
            if acknowledged {
                app.core
                    .tree_mut()
                    .reorder_children(root, &[ids[1], ids[0], ids[2]]);
                app.build_layout();
            }
            let start = output.get_ref().bytes.len();
            app.render_retained(&mut output, (80, 24)).unwrap();
            assert!(patch(&output, start).contains("\x1b[2J"));
            let mut fresh = RetainedPresenter::new(Sink::default());
            app.render_retained(&mut fresh, (80, 24)).unwrap();
            assert_eq!(&output.get_ref().bytes[start..], fresh.get_ref().bytes);
            if !acknowledged {
                app.core
                    .tree_mut()
                    .reorder_children(root, &[ids[1], ids[0], ids[2]]);
                app.build_layout();
                app.render_retained(&mut output, (80, 24)).unwrap();
            }
        }
    }
}

#[test]
fn picker_scroll_fallback_preserves_area_focus_and_uses_same_area_selection() {
    let mut a = ScrollArea::new();
    let mut b = ScrollArea::new();
    for i in 0..30 {
        a = a.child(Select::new().option(format!("A{i}")).option("other"));
        b = b.child(RadioGroup::new().option(format!("B{i}")).option("other"));
    }
    let mut app = retained_app().unwrap().child(a).child(b);
    app.handle_resize((80, 16));
    work(&app, 0, 0, 1);
    let area = app.scroll_area_ids[1];
    app.app.set_selected_index(
        app.selectables
            .iter()
            .position(|s| s.scroll_area() == Some(area))
            .unwrap(),
    );
    app.sync_focused_scroll_area();
    app.app.scroll_page_down();
    app.build_layout();
    assert_eq!(app.app.focused_scroll_area(), Some(area));
    assert_eq!(
        app.selectables[app.app.selected_index()].scroll_area(),
        Some(area)
    );
    let identity = app.selectables[app.app.selected_index()].id();
    let pages = app.app.scroll_pages().to_vec();
    let root = app.core.tree().root();
    let ids = app.core.tree().get(root).unwrap().children.clone();
    assert!(app
        .core
        .tree_mut()
        .reorder_children(root, &[ids[1], ids[0]]));
    app.build_layout();
    work(&app, 0, 0, 1);
    assert_eq!(app.app.focused_scroll_area(), Some(area));
    assert_eq!(app.app.scroll_pages(), pages);
    assert_eq!(app.selectables[app.app.selected_index()].id(), identity);
    app.adjust_selected(true);
    work(&app, 0, 0, 1);
    uncached_matches(&mut app);
    app.handle_resize((40, 10));
    assert_eq!(app.app.focused_scroll_area(), Some(area));
    assert_eq!(
        app.selectables[app.app.selected_index()].scroll_area(),
        Some(area)
    );
    uncached_matches(&mut app);
}

pub(super) fn work(app: &Mikui, projected: usize, reused: usize, fallbacks: usize) {
    assert_eq!(
        app.retained_layout.as_ref().unwrap().work,
        Work {
            projected,
            reused,
            fallbacks
        }
    );
}

// Compare all projection fields and the actual styled frame, with the same
// live cursor/edit/scroll state. The oracle is the unchanged two-pass route.
pub(super) fn uncached_matches(app: &mut Mikui) {
    let size = app.app.last_terminal_size();
    let (layout, selectables, stats) = build_layout_for_height(
        app.core.tree_mut(),
        app.app.scroll_pages(),
        size.1,
        usize::from(size.0),
        None,
    );
    assert_eq!(app.layout, layout);
    assert_eq!(format!("{:?}", app.selectables), format!("{selectables:?}"));
    assert_eq!(app.scroll_area_count, stats.scroll_area_count);
    let cached = frame(app, size).rows;
    let old_layout = std::mem::replace(&mut app.layout, layout);
    let old_selectables = std::mem::replace(&mut app.selectables, selectables);
    assert_eq!(cached, frame(app, size).rows);
    app.layout = old_layout;
    app.selectables = old_selectables;
}

#[test]
fn action_and_unicode_edit_project_one_leaf_and_reuse_128_siblings() {
    let fired = Rc::new(Cell::new(0));
    let callback = fired.clone();
    let mut app = retained_app()
        .unwrap()
        .child(
            Toggle::new()
                .label("switch")
                .on_change(move |_| callback.set(callback.get() + 1)),
        )
        .child(TextField::new("aé界"));
    for i in 0..128 {
        app = app.child(Text::new(format!("stationary {i}")));
    }
    app.handle_resize((80, 24));
    work(&app, 130, 0, 0);
    uncached_matches(&mut app);
    let mut output = RetainedPresenter::new(Sink::default());
    app.render_retained(&mut output, (80, 24)).unwrap();
    app.handle_enter(); // Normal action -> tree mutation -> build_layout.
    assert_eq!(fired.get(), 1);
    work(&app, 1, 129, 0);
    uncached_matches(&mut app);
    assert_eq!(app.render_retained(&mut output, (80, 24)).unwrap(), 1);
    app.build_layout();
    work(&app, 0, 130, 0);
    let bytes = output.get_ref().bytes.len();
    let flushes = output.get_ref().flushes;
    assert_eq!(app.render_retained(&mut output, (80, 24)).unwrap(), 0);
    assert_eq!(
        (output.get_ref().bytes.len(), output.get_ref().flushes),
        (bytes, flushes)
    );

    app.app.set_selected_index(1);
    let identity = app.selectables[1].id();
    app.handle_enter();
    app.apply_text_field_editing_key(KeyEvent::new(KeyCode::Left, KeyModifiers::SHIFT));
    app.apply_text_field_editing_key(KeyEvent::new(KeyCode::Char('λ'), KeyModifiers::NONE));
    work(&app, 1, 129, 0);
    assert!(app.editing);
    assert_eq!(app.selectables[app.app.selected_index()].id(), identity);
    assert!(matches!(&app.selectables[1], Selectable::TextField(f) if f.value == "aéλ"));
    uncached_matches(&mut app);
}

#[test]
fn keyed_moves_updates_inserts_and_removals_rebase_controls_and_keep_selection() {
    let mut app = retained_app()
        .unwrap()
        .child(Button::new("first"))
        .child(TextField::new("selected"))
        .child(Toggle::new().label("switch"))
        .child(Text::new("stationary"));
    app.handle_resize((80, 24));
    app.app.set_selected_index(1);
    let selected = app.selectables[1].id();
    app.handle_enter();
    let root = app.core.tree().root();
    let ids = app.core.tree().get(root).unwrap().children.clone();
    let old = [
        ("field", ids[1]),
        ("toggle", ids[2]),
        ("button", ids[0]),
        ("text", ids[3]),
    ];
    assert!(app
        .core
        .tree_mut()
        .reorder_children(root, &[ids[1], ids[2], ids[0], ids[3]]));
    app.build_layout();
    work(&app, 0, 4, 0);
    assert_eq!(app.selectables[app.app.selected_index()].id(), selected);
    assert_eq!(app.app.selected_index(), 0);
    assert!(app.editing);
    uncached_matches(&mut app);

    let fired = Rc::new(Cell::new(false));
    let callback = fired.clone();
    let action = app
        .core
        .tree_mut()
        .actions_mut()
        .register_local(move |_| callback.set(true));
    let new = ["button", "insert", "field", "text"];
    let mut inserted = None;
    for op in diff_keyed(&old, &new, |key, _| *key == "button") {
        match op {
            DiffOp::Insert { .. } => {
                inserted = Some(
                    app.core
                        .tree_mut()
                        .push_text(root, "inserted", TextVariant::Body, "")
                        .unwrap(),
                )
            }
            DiffOp::Remove { node, .. } => {
                app.core.tree_mut().remove_node(node).unwrap();
            }
            DiffOp::Move {
                key: "button",
                node,
                ..
            }
            | DiffOp::Update {
                key: "button",
                node,
                ..
            } => {
                app.core.tree_mut().set_button_props(
                    node,
                    "updated",
                    ButtonVariant::Destructive,
                    Some(action),
                );
            }
            _ => {}
        }
    }
    let inserted = inserted.unwrap();
    assert!(app
        .core
        .tree_mut()
        .reorder_children(root, &[ids[0], inserted, ids[1], ids[3]]));
    app.build_layout();
    work(&app, 2, 2, 0);
    assert_eq!(app.selectables[app.app.selected_index()].id(), selected);
    assert_eq!(app.app.selected_index(), 1);
    assert!(app.editing);
    uncached_matches(&mut app);
    app.stop_editing();
    app.app.set_selected_index(0);
    app.activate_selected();
    assert!(
        fired.get(),
        "reused positions must not retain an old action"
    );
    work(&app, 0, 4, 0);
    assert_ne!(
        inserted, ids[2],
        "recycled arena slots must have fresh identity"
    );
}

#[test]
fn classes_props_root_style_and_resize_invalidate_without_dirty_bit_assumptions() {
    let mut app = retained_app()
        .unwrap()
        .child(Button::new("button"))
        .child(Toggle::new().label("toggle"))
        .child(Text::new("text"));
    app.handle_resize((80, 24));
    let root = app.core.tree().root();
    let ids = app.core.tree().get(root).unwrap().children.clone();
    app.core.tree_mut().set_class(ids[0], "hidden").unwrap();
    app.build_layout();
    work(&app, 1, 2, 0);
    uncached_matches(&mut app);
    app.core
        .tree_mut()
        .set_class(ids[0], "hidden sm:block")
        .unwrap();
    app.core.tree_mut().set_custom_props(
        ids[1],
        &serde_json::json!({"label":"changed", "checked":true, "disabled":true}),
    );
    app.core
        .tree_mut()
        .set_text_props(ids[2], "heading", TextVariant::Heading1);
    app.core.tree_mut().clear_dirty();
    app.build_layout();
    work(&app, 3, 0, 0);
    uncached_matches(&mut app);
    app.core
        .tree_mut()
        .set_class(root, "bg-primary text-destructive")
        .unwrap();
    app.core.tree_mut().set_opacity(root, 0.5);
    app.build_layout();
    work(&app, 3, 0, 0);
    uncached_matches(&mut app);
    app.core.tree_mut().set_class(root, "hidden").unwrap();
    app.build_layout();
    assert!(app.layout.is_empty());
    uncached_matches(&mut app);
    app.core.tree_mut().set_class(root, "").unwrap();
    app.build_layout();
    for size in [(32, 12), (0, 0), (80, 24)] {
        app.editing = true;
        app.handle_resize(size);
        work(&app, 3, 0, 0);
        assert!(!app.editing);
        uncached_matches(&mut app);
    }
}

#[test]
fn unsupported_modal_tree_falls_back_and_removal_reenters_with_fresh_layout() {
    use mikui_core::components::AlertDialog;
    let fired = Rc::new(Cell::new(false));
    let callback = fired.clone();
    let mut app = retained_app().unwrap().child(Button::new("sibling"));
    app.handle_resize((80, 24));
    app = app.child(
        AlertDialog::new("Delete")
            .title("Confirm")
            .on_action(move || callback.set(true)),
    );
    app.build_layout();
    work(&app, 0, 0, 1);
    app.app.set_selected_index(1);
    app.handle_enter();
    work(&app, 0, 0, 1);
    uncached_matches(&mut app);
    app.move_alert_dialog_highlight(1);
    app.confirm_alert_dialog();
    assert!(fired.get());
    uncached_matches(&mut app);
    let root = app.core.tree().root();
    let children = app.core.tree().get(root).unwrap().children.clone();
    for id in &children[1..] {
        app.core.tree_mut().remove_node(*id).unwrap();
    }
    app.build_layout();
    work(&app, 1, 0, 0);
    uncached_matches(&mut app);
    app.build_layout();
    work(&app, 0, 1, 0);
}

#[test]
fn scroll_fallback_keeps_area_identity_pages_and_selection_across_reorder() {
    let mut a = ScrollArea::new();
    let mut b = ScrollArea::new();
    for i in 0..25 {
        a = a.child(Button::new(format!("A{i}")));
        b = b.child(Button::new(format!("B{i}")));
    }
    let mut app = retained_app().unwrap().child(a).child(b);
    app.handle_resize((120, 24));
    work(&app, 0, 0, 1);
    app.app.focus_next_scroll_area(&app.scroll_area_ids);
    let area = app.app.focused_scroll_area().unwrap();
    app.app.set_selected_index(
        app.selectables
            .iter()
            .position(|s| s.scroll_area() == Some(area))
            .unwrap(),
    );
    app.app.scroll_page_down();
    app.build_layout();
    let selected = app.selectables[app.app.selected_index()].id();
    let pages = app.app.scroll_pages().to_vec();
    let root = app.core.tree().root();
    let ids = app.core.tree().get(root).unwrap().children.clone();
    assert!(app
        .core
        .tree_mut()
        .reorder_children(root, &[ids[1], ids[0]]));
    app.build_layout();
    work(&app, 0, 0, 1);
    assert_eq!(app.app.focused_scroll_area(), Some(area));
    assert_eq!(app.selectables[app.app.selected_index()].id(), selected);
    assert_eq!(app.app.scroll_pages(), pages);
    uncached_matches(&mut app);
    app.handle_resize((80, 16));
    assert_eq!(app.app.focused_scroll_area(), Some(area));
    assert_eq!(
        app.selectables[app.app.selected_index()].scroll_area(),
        Some(area)
    );
    uncached_matches(&mut app);
}
