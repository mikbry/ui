use super::*;
use crate::components::retained_layout::Work;
use mikui_runtime::{diff_keyed, DiffOp, TextVariant};

fn work(app: &Mikui, projected: usize, reused: usize, fallbacks: usize) {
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
fn uncached_matches(app: &mut Mikui) {
    let size = app.app.last_terminal_size();
    let (layout, selectables, stats) = build_layout_for_height(
        app.core.tree_mut(),
        app.app.scroll_pages(),
        size.1,
        usize::from(size.0),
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
