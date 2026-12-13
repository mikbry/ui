use super::layout::{ansi_matches, uncached_matches, work};
use super::*;
use crate::components::SelectableId;
use mikui_runtime::{ButtonVariant, TextVariant};

#[test]
fn live_action_removes_keyed_rows_reuses_survivors_and_bounds_physical_damage() {
    let mut app = retained_app()
        .unwrap()
        .child(Text::new("stationary prefix"))
        .child(Button::new("remove rows"))
        .child(Button::new("doomed").on_press(|| panic!("retired action")))
        .child(Text::new("doomed text"))
        .child(TextField::new("aé界"))
        .child(Button::new("survivor"));
    app.handle_resize((80, 24));
    let root = app.core.tree().root();
    let ids: Vec<_> = app.core.tree().get(root).unwrap().children.clone();
    let action = app.core.tree_mut().actions_mut().register_remote();
    app.core.tree_mut().set_button_props(
        ids[1],
        "remove rows",
        ButtonVariant::Primary,
        Some(action),
    );
    let retired = app.selectables[1].on_activate().unwrap();
    let removed = [ids[2], ids[3]];
    let selected_button = ids[1];
    let removals = Cell::new(0);
    app.core
        .tree_mut()
        .actions_mut()
        .set_remote_hook(move |tree, fired| {
            assert_eq!(fired, action);
            if removals.get() == 0 {
                tree.remove_node(removed[0]).unwrap();
                tree.remove_node(removed[1]).unwrap();
                assert!(tree.remove_node(removed[0]).is_none());
                assert!(!tree.set_text(removed[1], "stale"));
            } else {
                tree.remove_node(selected_button).unwrap();
            }
            removals.set(removals.get() + 1);
        });
    app.build_layout();
    let mut cached = RetainedPresenter::new(Sink::default());
    let mut fresh = RetainedPresenter::new(Sink::default());
    ansi_matches(&mut app, &mut cached, &mut fresh);
    let start = cached.get_ref().bytes.len();
    app.handle_enter(); // Real action hook -> tree mutation -> layout rebuild.
    work(&app, 0, 4, 0);
    assert_eq!(
        app.selectables[app.app.selected_index()].id(),
        SelectableId::Node(ids[1])
    );
    assert!(!app.core.tree().actions().contains(retired));
    uncached_matches(&mut app);
    ansi_matches(&mut app, &mut cached, &mut fresh);
    let damage = patch(&cached, start);
    // The normal Text spacer and content-relative footer participate in
    // damage: field/survivor move to 6/7; old content/footer rows clear.
    // The prefix and selected button stay put.
    let addresses: Vec<_> = (1..=24)
        .filter(|row| damage.contains(&format!("\x1b[{row};1H")))
        .collect();
    assert_eq!(addresses, [6, 7, 9, 10, 13]);
    assert!(damage.contains("aé界") && damage.contains("survivor"));
    assert!(!damage.contains("stationary prefix") && !damage.contains("remove rows"));
    assert!(!damage.contains("\x1b[2J"));
    assert!(
        damage.contains("Quit"),
        "the existing footer moves with content"
    );
    let end = cached.get_ref().bytes.len();
    let flushes = cached.get_ref().flushes;
    app.build_layout();
    work(&app, 0, 4, 0);
    ansi_matches(&mut app, &mut cached, &mut fresh);
    assert_eq!(
        (cached.get_ref().bytes.len(), cached.get_ref().flushes),
        (end, flushes)
    );
    // The same selected action can remove itself; fallback selects the field
    // without starting editing. These are also the host witness's addresses.
    app.handle_enter();
    work(&app, 0, 3, 0);
    assert!(!app.editing);
    assert_eq!(
        app.selectables[app.app.selected_index()].id(),
        SelectableId::Node(ids[4])
    );
    ansi_matches(&mut app, &mut cached, &mut fresh);
    let damage = patch(&cached, end);
    let addresses: Vec<_> = (1..=24)
        .filter(|row| damage.contains(&format!("\x1b[{row};1H")))
        .collect();
    assert_eq!(addresses, [5, 6, 7, 9, 10]);
    assert!(!damage.contains("stationary prefix") && !damage.contains("\x1b[2J"));
    assert!(!app.core.tree().actions().contains(action));
}

#[test]
fn removing_neighbors_keeps_unicode_edit_focus_and_new_generations_do_not_inherit_editing() {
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
    let field = app.core.tree().get(ids[1]).unwrap().clone();
    let mut cached = RetainedPresenter::new(Sink::default());
    let mut fresh = RetainedPresenter::new(Sink::default());
    ansi_matches(&mut app, &mut cached, &mut fresh);
    for id in [ids[0], ids[2]] {
        app.core.tree_mut().remove_node(id).unwrap();
        app.build_layout();
        work(&app, 0, if id == ids[0] { 2 } else { 1 }, 0);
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
    app.core.tree_mut().remove_node(ids[1]).unwrap();
    let replacement = app
        .core
        .tree_mut()
        .push_text_field(root, "replacement", "", "", false, false, None)
        .unwrap();
    assert_eq!(replacement.index(), ids[1].index());
    assert_ne!(replacement, ids[1]);
    assert!(app.core.tree_mut().remove_node(ids[1]).is_none());
    assert!(!app.core.tree_mut().focus_text_field(ids[1]));
    assert!(!app
        .core
        .tree_mut()
        .set_text_field_value(ids[1], "stale", 0, None));
    app.build_layout();
    work(&app, 1, 0, 0);
    assert!(
        !app.editing,
        "a recycled field must require Enter before typing"
    );
    assert_eq!(app.core.tree().focused_text_field(), None);
    assert_eq!(
        app.selectables[app.app.selected_index()].id(),
        SelectableId::Node(replacement)
    );
    uncached_matches(&mut app);
    ansi_matches(&mut app, &mut cached, &mut fresh);
    app.core.tree_mut().remove_node(replacement).unwrap();
    app.build_layout();
    work(&app, 0, 0, 0);
    assert!(app.selectables.is_empty());
    assert_eq!(app.app.selected_index(), 0);
    assert!(!app.editing);
    ansi_matches(&mut app, &mut cached, &mut fresh);
    // A nonselectable replacement remains ordinary content, with no stale key.
    let text = app
        .core
        .tree_mut()
        .push_text(root, "plain", TextVariant::Body, "")
        .unwrap();
    app.build_layout();
    work(&app, 1, 0, 0);
    assert!(app.selectables.is_empty());
    assert!(!app.core.tree_mut().set_text(replacement, "stale"));
    assert!(app.core.tree().get(text).is_some());
}

#[test]
fn removed_edit_target_does_not_transfer_to_surviving_field_and_output_retries_in_full() {
    for flush in [false, true] {
        let mut app = retained_app()
            .unwrap()
            .child(Text::new("stationary"))
            .child(Button::new("before"))
            .child(TextField::new("removed"))
            .child(TextField::new("aé界"))
            .child(Button::new("after"));
        app.handle_resize((80, 24));
        let root = app.core.tree().root();
        let ids = app.core.tree().get(root).unwrap().children.clone();
        app.app.set_selected_index(1);
        app.handle_enter();
        app.core.tree_mut().focus_text_field(ids[2]);
        let survivor = app.core.tree().get(ids[3]).unwrap().clone();
        let sink = Sink::default();
        let fail_write = sink.fail_write.clone();
        let fail_flush = sink.fail_flush.clone();
        let mut output = RetainedPresenter::new(sink);
        app.render_retained(&mut output, (80, 24)).unwrap();
        app.core.tree_mut().remove_node(ids[2]).unwrap();
        app.build_layout();
        work(&app, 0, 4, 0);
        assert!(!app.editing);
        assert_eq!(app.core.tree().focused_text_field(), None);
        assert_eq!(
            app.selectables[app.app.selected_index()].id(),
            SelectableId::Node(ids[3])
        );
        assert_eq!(app.core.tree().get(ids[3]).unwrap(), &survivor);
        fail_write.set(!flush);
        fail_flush.set(flush);
        assert!(app.render_retained(&mut output, (80, 24)).is_err());
        fail_flush.set(false);
        let start = output.get_ref().bytes.len();
        app.render_retained(&mut output, (80, 24)).unwrap();
        assert!(patch(&output, start).contains("\x1b[2J"));
        let mut fresh = RetainedPresenter::new(Sink::default());
        app.render_retained(&mut fresh, (80, 24)).unwrap();
        assert_eq!(&output.get_ref().bytes[start..], fresh.get_ref().bytes);
        let end = output.get_ref().bytes.len();
        let flushes = output.get_ref().flushes;
        assert_eq!(app.render_retained(&mut output, (80, 24)).unwrap(), 0);
        assert_eq!(
            (output.get_ref().bytes.len(), output.get_ref().flushes),
            (end, flushes)
        );
    }
}
