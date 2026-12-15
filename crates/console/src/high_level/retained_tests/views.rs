use super::layout::{ansi_matches, uncached_matches, work};
use super::*;
use crate::components::SelectableId;
use mikui_core::components::{AlertDialog, AspectRatio, View};
use std::num::NonZeroU32;

#[test]
fn nested_action_and_keyed_reorder_reuse_rows_and_preserve_editing() {
    let mut app = retained_app()
        .unwrap()
        .child(
            View::new()
                .class("flex flex-col gap-3 p-4 w-24")
                .child(
                    View::new()
                        .child(Button::new("Update nested text"))
                        .child(Text::new("before"))
                        .child(TextField::new("aé界")),
                )
                .child(Text::new("Stationary inside")),
        )
        .child(View::new().child(Text::new("Stationary outside")));
    let tree = app.core.tree_mut();
    let groups = tree.get(tree.root()).unwrap().children.clone();
    let inner = tree.get(groups[0]).unwrap().children[0];
    let ids = tree.get(inner).unwrap().children.clone();
    let [button, label, field] = ids[..] else {
        unreachable!();
    };
    let action = tree.actions_mut().register_remote();
    assert!(tree.set_button_props(
        button,
        "Update nested text",
        mikui_runtime::ButtonVariant::Primary,
        Some(action),
    ));
    let calls = Rc::new(Cell::new(0));
    let called = calls.clone();
    tree.actions_mut().set_remote_hook(move |tree, fired| {
        assert_eq!(fired, action);
        called.set(called.get() + 1);
        tree.set_text(label, if called.get() == 1 { "after" } else { "again" });
    });
    let size = (80, 24);
    app.handle_resize(size);
    work(&app, 5, 0, 0);
    let mut cached = RetainedPresenter::new(Sink::default());
    let mut fresh = RetainedPresenter::new(Sink::default());
    uncached_matches(&mut app);
    ansi_matches(&mut app, &mut cached, &mut fresh);

    let before = cached.get_ref().bytes.len();
    app.handle_enter();
    assert_eq!(calls.get(), 1);
    work(&app, 1, 4, 0);
    ansi_matches(&mut app, &mut cached, &mut fresh);
    let damage = patch(&cached, before);
    assert!(damage.contains("after"));
    assert!(!damage.contains("Stationary"));
    assert!(!damage.contains("\x1b[2J"));
    assert_eq!(
        app.selectables[app.app.selected_index()].id(),
        SelectableId::Node(button)
    );
    assert_eq!(
        app.selectables[app.app.selected_index()].on_activate(),
        Some(action)
    );

    app.app.set_selected_index(1);
    app.handle_enter();
    app.core.tree_mut().focus_text_field(field);
    app.apply_text_field_editing_key(KeyEvent::new(KeyCode::Left, KeyModifiers::SHIFT));
    let editor = app.core.tree().get(field).unwrap().clone();
    let root = app.core.tree().root();
    assert!(app
        .core
        .tree_mut()
        .reorder_children(inner, &[field, label, button]));
    assert!(app
        .core
        .tree_mut()
        .reorder_children(root, &[groups[1], groups[0]]));
    app.build_layout();
    work(&app, 0, 5, 0);
    assert_eq!(app.app.selected_index(), 0);
    assert_eq!(app.selectables[0].id(), SelectableId::Node(field));
    assert_eq!(app.selectables[1].on_activate(), Some(action));
    assert_eq!(app.core.tree().get(field).unwrap(), &editor);
    assert_eq!(app.core.tree().focused_text_field(), Some(field));
    assert!(app.editing);
    uncached_matches(&mut app);
    ansi_matches(&mut app, &mut cached, &mut fresh);
    app.apply_text_field_editing_key(KeyEvent::new(KeyCode::Char('λ'), KeyModifiers::NONE));
    work(&app, 1, 4, 0);
    assert!(matches!(&app.selectables[0], Selectable::TextField(f) if f.value == "aéλ"));
    ansi_matches(&mut app, &mut cached, &mut fresh);
    app.stop_editing();
    app.app.set_selected_index(1);
    app.handle_enter();
    assert_eq!(calls.get(), 2);
    work(&app, 1, 4, 0);
    ansi_matches(&mut app, &mut cached, &mut fresh);
    let before = (cached.get_ref().bytes.len(), cached.get_ref().flushes);
    app.build_layout();
    work(&app, 0, 5, 0);
    ansi_matches(&mut app, &mut cached, &mut fresh);
    assert_eq!(
        (cached.get_ref().bytes.len(), cached.get_ref().flushes),
        before
    );
}

#[test]
fn nested_view_context_invalidates_only_affected_leaves() {
    let mut app = retained_app()
        .unwrap()
        .child(
            View::new().class("bg-card").child(
                View::new()
                    .class("text-muted-foreground")
                    .child(TextField::new("editor"))
                    .child(Text::new("A long nested line with wide cells 界界")),
            ),
        )
        .child(View::new().child(TextField::new("sibling")));
    let tree = app.core.tree_mut();
    let outer = tree.get(tree.root()).unwrap().children[0];
    let inner = tree.get(outer).unwrap().children[0];
    tree.set_opacity(outer, 0.8);
    tree.set_opacity(inner, 0.6);
    app.handle_resize((80, 24));
    work(&app, 3, 0, 0);
    let mut cached = RetainedPresenter::new(Sink::default());
    let mut fresh = RetainedPresenter::new(Sink::default());
    uncached_matches(&mut app);
    ansi_matches(&mut app, &mut cached, &mut fresh);
    app.handle_enter();
    assert!(app.editing);

    for (class, projected) in [
        ("hidden sm:block text-muted-foreground w-16 p-4 gap-3", 0),
        ("text-foreground", 2),
        ("hidden text-foreground", 2),
        ("text-foreground", 2),
    ] {
        app.core.tree_mut().set_class(inner, class).unwrap();
        app.build_layout();
        work(&app, projected, 3 - projected, 0);
        uncached_matches(&mut app);
        ansi_matches(&mut app, &mut cached, &mut fresh);
        if class == "hidden text-foreground" {
            assert!(!app.editing);
            assert_eq!(app.selectables.len(), 1);
            assert_eq!(app.selectables[0].label(), "sibling");
        }
    }
    app.core.tree_mut().set_opacity(outer, 1.0);
    app.build_layout();
    work(&app, 2, 1, 0);
    uncached_matches(&mut app);
    ansi_matches(&mut app, &mut cached, &mut fresh);
    for size in [(19, 9), (0, 0), (80, 24)] {
        app.handle_resize(size);
        work(&app, 3, 0, 0);
        uncached_matches(&mut app);
        ansi_matches(&mut app, &mut cached, &mut fresh);
    }
}

#[test]
fn nested_scroll_lazy_overlay_and_measured_view_use_the_full_walker() {
    use mikui_core::components::Component;

    fn check_fallback(child: impl Component + 'static, class: &str) {
        let mut app = retained_app()
            .unwrap()
            .child(View::new().child(Text::new("Cached sibling")))
            .child(View::new().class(class).child(child));
        app.handle_resize((40, 16));
        work(&app, 0, 0, 1);
        uncached_matches(&mut app);
        let tree = app.core.tree_mut();
        let unsupported = tree.get(tree.root()).unwrap().children[1];
        tree.remove_node(unsupported).unwrap();
        app.build_layout();
        work(&app, 1, 0, 0);
        uncached_matches(&mut app);
    }

    check_fallback(ScrollArea::new().child(Text::new("scroll")), "");
    check_fallback(
        ScrollArea::windowed(25, NonZeroU32::new(16).unwrap(), |i| {
            Text::new(format!("row {i}"))
        }),
        "",
    );
    check_fallback(AlertDialog::new("Trigger"), "hidden");
    check_fallback(
        AspectRatio::new()
            .class("w-20")
            .ratio(2, 1)
            .child(Text::new("Measured")),
        "w-24 p-2 gap-3",
    );
}

#[test]
fn direction_changes_keep_controls_and_nested_overrides_in_source_order() {
    use mikui_runtime::Direction::{Ltr, Rtl};
    let called = Rc::new(Cell::new(false));
    let flag = called.clone();
    let mut app = retained_app().unwrap().child(
        View::new()
            .child(Text::new("界 12"))
            .child(Button::new("Start").on_press(move || flag.set(true)))
            .child(
                View::new()
                    .direction(Ltr)
                    .child(Text::new("INV"))
                    .child(Button::new("End")),
            ),
    );
    app.handle_resize((24, 16));
    let outer = app
        .core
        .tree()
        .get(app.core.tree().root())
        .unwrap()
        .children[0];
    let first = app.selectables[0].id();
    let action = app.selectables[0].on_activate();
    app.core.tree_mut().set_direction(outer, Some(Rtl));
    app.build_layout();
    work(&app, 2, 2, 0);
    uncached_matches(&mut app);
    assert_eq!(
        app.layout[0],
        Line::Body(format!("{}界 12", " ".repeat(15)))
    );
    assert_eq!(app.layout[3], Line::Body("INV".into()));
    assert_eq!(app.selectables[app.app.selected_index()].id(), first);
    assert_eq!(app.selectables[0].on_activate(), action);
    app.handle_enter();
    assert!(called.get());
    app.handle_resize((5, 12));
    assert_eq!(app.layout[0], Line::Body("界 12".into()));
}

#[test]
fn items_and_joined_buttons_mirror_paint_but_keep_logical_activation_order() {
    use mikui_core::components::{ButtonGroup, Item};
    use mikui_runtime::Direction::{Ltr, Rtl};

    let calls = Rc::new(Cell::new(0));
    let button = |label, digit| {
        let calls = calls.clone();
        Button::new(label).on_press(move || calls.set(calls.get() * 10 + digit))
    };
    let mut app = retained_app().unwrap().child(
        View::new()
            .direction(Rtl)
            .child(
                Item::new("界")
                    .description("Status")
                    .action(button("Go", 1)),
            )
            .child(
                ButtonGroup::new()
                    .child(button("A", 2))
                    .separator()
                    .child(button("B", 3)),
            )
            .child(
                View::new()
                    .direction(Ltr)
                    .child(Item::new("Inner").action(button("Run", 4)))
                    .child(
                        ButtonGroup::new()
                            .child(button("C", 5))
                            .separator()
                            .child(button("D", 6)),
                    ),
            ),
    );
    let size = (32, 18);
    app.handle_resize(size);
    let painted = frame(&app, size);
    let row = |index: usize| {
        painted.rows[index]
            .iter()
            .map(|s| s.content().as_str())
            .collect::<String>()
    };
    assert_eq!(row(2), format!("{}界", " ".repeat(28)));
    assert_eq!(row(3), format!("{}Status", " ".repeat(24)));
    assert_eq!(row(4), format!("{}[ Go ]", " ".repeat(22)));
    assert_eq!(row(5), format!("{}[ B ]│[ A ]", " ".repeat(17)));
    assert_eq!(row(6), "  Inner");
    assert_eq!(row(7), "    [ Run ]");
    assert_eq!(row(8), "    [ C ]│[ D ]");

    let identities: Vec<_> = app
        .selectables
        .iter()
        .map(|s| (s.id(), s.on_activate()))
        .collect();
    for (index, label) in ["Go", "A", "B", "Run", "C", "D"].into_iter().enumerate() {
        let selected = &app.selectables[app.app.selected_index()];
        assert_eq!(selected.label(), label);
        assert_eq!((selected.id(), selected.on_activate()), identities[index]);
        app.handle_enter();
        app.app.select_next(app.selectables.len());
    }
    assert_eq!(calls.get(), 123456);
}
