use super::layout::{ansi_matches, uncached_matches, work};
use super::*;
use crate::components::ConsoleCombobox;
use crossterm::event::{MouseButton, MouseEvent, MouseEventKind};
use mikui_core::components::{Combobox, View};
use std::cell::RefCell;

fn fruit() -> Combobox {
    Combobox::new("Fruit")
        .placeholder("Find fruit")
        .empty_message("Nothing here")
        .item("Apple")
        .item_disabled("Apricot")
        .item("Avocado")
        .item("Banana")
        .item("Mango")
        .item("Pear")
        .item("Pêche")
}

fn field(app: &Mikui) -> &ConsoleCombobox {
    let Selectable::Combobox(field) = &app.selectables[app.app.selected_index()] else {
        panic!("expected Combobox")
    };
    field
}

fn key(app: &mut Mikui, code: KeyCode) {
    assert!(app.combobox_event(&Event::Key(KeyEvent::new(code, KeyModifiers::NONE))));
}

fn mouse(app: &mut Mikui, column: u16, row: u16, down: bool) -> bool {
    let kind = if down {
        MouseEventKind::Down(MouseButton::Left)
    } else {
        MouseEventKind::Up(MouseButton::Left)
    };
    app.combobox_mouse(MouseEvent {
        kind,
        column,
        row,
        modifiers: KeyModifiers::NONE,
    })
}

fn click(app: &mut Mikui, row: u16) {
    mouse(app, 5, row, true);
    mouse(app, 5, row, false);
}

fn screen(app: &Mikui) -> String {
    frame(app, app.app.last_terminal_size())
        .rows
        .iter()
        .map(|row| {
            row.iter()
                .map(|span| span.content().as_str())
                .collect::<String>()
        })
        .collect::<Vec<_>>()
        .join("\n")
}

#[test]
fn tab_to_hover_card_replaces_results_without_committing() {
    let mut app = retained_app()
        .unwrap()
        .child(fruit().value(3).on_select(|_| panic!("unexpected commit")))
        .child(mikui_core::components::HoverCard::new("Details").content("Preview text"));
    app.handle_resize((80, 14));
    app.handle_enter();
    key(&mut app, KeyCode::Down);
    assert!(screen(&app).contains("Avocado"));
    key(&mut app, KeyCode::Tab);
    let preview = screen(&app);
    assert!(preview.contains("Fruit [Banana]"));
    assert!(preview.contains("Preview text"));
    assert!(!preview.contains("Avocado"));
    uncached_matches(&mut app);

    app.app.select_prev(app.selectables.len());
    app.sync_focused_scroll_area();
    assert!(!screen(&app).contains("Preview text"));
    app.handle_enter();
    assert!(field(&app).open);
    uncached_matches(&mut app);
}

#[test]
fn filtered_confirmation_uses_live_original_index_and_retains_siblings() {
    let hits = Rc::new(RefCell::new(Vec::new()));
    let output = hits.clone();
    let mut app = retained_app()
        .unwrap()
        .child(Button::new("stationary"))
        .child(View::new().child(fruit().on_select(move |i| output.borrow_mut().push(i))))
        .child(TextField::new("underneath"));
    app.handle_resize((80, 14));
    app.app.set_selected_index(1);
    let id = field(&app).node;
    let mut cached = RetainedPresenter::new(Sink::default());
    let mut fresh = RetainedPresenter::new(Sink::default());
    ansi_matches(&mut app, &mut cached, &mut fresh);
    let initial = cached.get_ref().bytes.len();
    app.handle_enter();
    work(&app, 1, 2, 0);
    assert_eq!(field(&app).results(10).len(), 5);
    assert!(screen(&app).contains("(disabled)  Apricot"));
    assert!(!screen(&app).contains("Pêche"));
    ansi_matches(&mut app, &mut cached, &mut fresh);
    key(&mut app, KeyCode::Up);
    assert!(screen(&app).contains(">  Pêche"));
    for code in [KeyCode::Char('A'), KeyCode::Down, KeyCode::Enter] {
        key(&mut app, code);
        work(&app, 1, 2, 0);
        assert_eq!(field(&app).node, id);
        uncached_matches(&mut app);
        ansi_matches(&mut app, &mut cached, &mut fresh);
    }
    assert_eq!(*hits.borrow(), [2]);
    assert!(screen(&app).contains("Fruit [Avocado]"));
    assert!(screen(&app).contains("underneath"));
    assert!(!patch(&cached, initial).contains("stationary"));
    let end = cached.get_ref().bytes.len();
    app.build_layout();
    work(&app, 0, 3, 0);
    ansi_matches(&mut app, &mut cached, &mut fresh);
    assert_eq!(cached.get_ref().bytes.len(), end);
}

#[test]
fn narrowing_a_conversation_keeps_combobox_and_attachment_callbacks_separate() {
    use mikui_core::components::{Attachment, Message};

    let selected = Rc::new(RefCell::new(Vec::new()));
    let indices = selected.clone();
    let opened = Rc::new(Cell::new(0));
    let count = opened.clone();
    let mut app = retained_app()
        .unwrap()
        .child(fruit().on_select(move |i| indices.borrow_mut().push(i)))
        .child(
            Message::new()
                .child(Attachment::new("Route.pdf").on_open(move || count.set(count.get() + 1))),
        );
    let mut cached = RetainedPresenter::new(Sink::default());
    let mut fresh = RetainedPresenter::new(Sink::default());
    app.handle_resize((40, 14));
    ansi_matches(&mut app, &mut cached, &mut fresh);
    app.handle_enter();
    key(&mut app, KeyCode::Char('v'));
    assert!(screen(&app).contains(">  Avocado"));
    app.handle_resize((18, 14));
    assert!(!field(&app).open);
    assert!(selected.borrow().is_empty());
    assert!(screen(&app).contains("[ Open Ro… ]"));
    ansi_matches(&mut app, &mut cached, &mut fresh);
    app.handle_enter();
    assert_eq!(field(&app).query, "v");
    key(&mut app, KeyCode::Enter);
    assert_eq!(*selected.borrow(), [2]);
    assert_eq!(opened.get(), 0);
    app.app.set_selected_index(1);
    app.handle_enter();
    assert_eq!(opened.get(), 1);
    assert_eq!(*selected.borrow(), [2]);
    ansi_matches(&mut app, &mut cached, &mut fresh);
}

#[test]
fn unicode_editing_empty_and_disabled_matches_dismiss_without_commit() {
    let mut app = retained_app()
        .unwrap()
        .child(fruit().value(3).on_select(|_| panic!("unexpected commit")))
        .child(fruit().disabled(true));
    app.handle_resize((80, 14));
    app.handle_enter();
    for code in [
        KeyCode::Char('ê'),
        KeyCode::Home,
        KeyCode::Char('P'),
        KeyCode::End,
        KeyCode::Char('q'),
        KeyCode::Left,
        KeyCode::Delete,
    ] {
        key(&mut app, code);
    }
    assert_eq!(field(&app).query, "Pê");
    assert!(screen(&app).contains(">  Pêche"));
    for code in [
        KeyCode::Backspace,
        KeyCode::Backspace,
        KeyCode::Char('r'),
        KeyCode::Char('i'),
        KeyCode::Enter,
    ] {
        key(&mut app, code);
    }
    assert!(field(&app).open);
    assert_eq!(field(&app).results(5).len(), 1);
    assert!(field(&app).results(5)[0].disabled);
    key(&mut app, KeyCode::Char('q'));
    key(&mut app, KeyCode::Enter);
    assert!(screen(&app).contains("Nothing here"));
    click(&mut app, 3);
    key(&mut app, KeyCode::Esc);
    assert_eq!(field(&app).value.as_deref(), Some("Banana"));
    app.handle_enter();
    assert_eq!(field(&app).query, "riq");
    key(&mut app, KeyCode::Tab);
    assert_eq!(app.app.selected_index(), 1);
    app.handle_enter();
    click(&mut app, 3);
    assert!(!field(&app).open);
    assert!(screen(&app).contains("(disabled) Fruit"));
}

#[test]
fn pointer_must_release_on_the_same_visible_enabled_row_of_the_same_revision() {
    let hits = Rc::new(RefCell::new(Vec::new()));
    let output = hits.clone();
    let mut app = retained_app()
        .unwrap()
        .child(Button::new("before"))
        .child(ScrollArea::new().child(fruit().on_select(move |i| output.borrow_mut().push(i))));
    app.handle_resize((80, 18));
    work(&app, 0, 0, 1);
    click(&mut app, 3);
    assert!(field(&app).open);
    assert_eq!(field(&app).scroll_area, app.app.focused_scroll_area());
    click(&mut app, 5); // Disabled.
    mouse(&mut app, 5, 6, true);
    mouse(&mut app, 5, 4, false);
    mouse(&mut app, 5, 6, true);
    mouse(&mut app, 60, 6, false);
    mouse(&mut app, 5, 6, true);
    let node = field(&app).node;
    let NodeKind::Custom { mut props, .. } = app.core.tree().get(node).unwrap().kind.clone() else {
        unreachable!()
    };
    props["options"][2]["label"] = "Almond".into();
    app.core.tree_mut().set_custom_props(node, &props);
    app.build_layout();
    mouse(&mut app, 5, 6, false);
    assert!(hits.borrow().is_empty());
    assert!(field(&app).open);
    key(&mut app, KeyCode::Char('m'));
    click(&mut app, 4);
    mouse(&mut app, 5, 4, false);
    assert_eq!(*hits.borrow(), [2]);
    assert_eq!(field(&app).value.as_deref(), Some("Almond"));
}

#[test]
fn keyed_reorder_preserves_open_query_and_caret_but_focus_loss_cancels_pending_press() {
    let mut app = retained_app()
        .unwrap()
        .child(fruit())
        .child(Button::new("next"));
    app.handle_resize((80, 14));
    app.handle_enter();
    key(&mut app, KeyCode::Char('p'));
    key(&mut app, KeyCode::Left);
    let root = app.core.tree().root();
    let ids = app.core.tree().get(root).unwrap().children.clone();
    app.core
        .tree_mut()
        .reorder_children(root, &[ids[1], ids[0]]);
    app.build_layout();
    work(&app, 0, 2, 0);
    key(&mut app, KeyCode::Char('a'));
    assert_eq!(field(&app).query, "ap");
    assert_eq!(field(&app).node, ids[0]);
    mouse(&mut app, 5, 4, true);
    app.combobox_event(&Event::FocusLost);
    mouse(&mut app, 5, 4, false);
    assert!(!field(&app).open);
    assert!(field(&app).value.is_none());
    app.handle_enter();
    key(&mut app, KeyCode::BackTab);
    assert_eq!(app.app.selected_index(), 0);
    click(&mut app, 3);
    mouse(&mut app, 5, 4, true);
    app.handle_resize((40, 10));
    mouse(&mut app, 5, 4, false);
    assert!(!field(&app).open);
    assert!(field(&app).value.is_none());
}

#[test]
fn tiny_viewports_clip_at_cell_boundaries_and_hit_the_visible_window_above() {
    let mut app = retained_app().unwrap().child(fruit());
    app.handle_resize((16, 4));
    app.handle_enter();
    key(&mut app, KeyCode::Up);
    assert!(screen(&app).contains(">  Pêche"));
    click(&mut app, 1);
    assert_eq!(field(&app).value.as_deref(), Some("Pêche"));
    for columns in 0..22 {
        app.handle_resize((columns, 4));
        app.handle_enter();
        if columns <= 5 {
            assert!(!field(&app).open);
            continue;
        }
        for c in "界界界界界界界界".chars() {
            key(&mut app, KeyCode::Char(c));
        }
        let text = screen(&app);
        assert!(text.lines().nth(2).unwrap().contains('|'), "{text}");
        assert!(text
            .lines()
            .all(|line| column_width(line) < usize::from(columns)));
    }
}

#[test]
fn narrow_field_scrolls_by_painted_columns_and_keeps_the_caret_visible() {
    let mut app = retained_app().unwrap().child(fruit());
    let size = (11, 8);
    app.handle_resize(size);
    app.handle_enter();
    // Four columns before the caret. Each heart joined to a flame without
    // an emoji selector paints in three columns, despite its layout width of two.
    for c in "❤‍🔥❤‍🔥".chars() {
        key(&mut app, KeyCode::Char(c));
    }
    let mut presenter = RetainedPresenter::new(Sink::default());
    app.render_retained(&mut presenter, size).unwrap();
    assert!(patch(&presenter, 0).contains("❤‍🔥|]"));
    assert_eq!(field(&app).query, "❤‍🔥❤‍🔥");
}

#[test]
fn press_only_confirmation_and_modal_ownership_prevent_accidental_activation() {
    let calls = Rc::new(Cell::new(0));
    let output = calls.clone();
    let mut app = retained_app()
        .unwrap()
        .child(mikui_core::components::AlertDialog::new("Continue?"))
        .child(fruit().on_select(move |_| output.set(output.get() + 1)));
    app.handle_resize((80, 20));
    app.handle_enter();
    let row = app
        .layout
        .iter()
        .position(|line| matches!(line, Line::Combobox(_)))
        .unwrap();
    click(&mut app, CONTENT_START_ROW + row as u16);
    assert_eq!(app.app.selected_index(), 0);
    app.close_selected_alert_dialog();
    app.app.set_selected_index(1);
    app.handle_enter();
    for kind in [KeyEventKind::Repeat, KeyEventKind::Release] {
        app.combobox_event(&Event::Key(KeyEvent::new_with_kind(
            KeyCode::Enter,
            KeyModifiers::NONE,
            kind,
        )));
    }
    app.combobox_event(&Event::Key(KeyEvent::new(
        KeyCode::Char('c'),
        KeyModifiers::CONTROL,
    )));
    assert!(field(&app).open);
    assert_eq!(field(&app).query, "");
    assert_eq!(calls.get(), 0);
    key(&mut app, KeyCode::Enter);
    assert_eq!(calls.get(), 1);
    assert!(app.combobox_event(&Event::Key(KeyEvent::new_with_kind(
        KeyCode::Enter,
        KeyModifiers::NONE,
        KeyEventKind::Repeat
    ))));
    assert!(!field(&app).open);
}

#[test]
fn split_fields_follow_visible_panes_and_keep_divider_and_scroll_focus() {
    use mikui_core::headless::{PanelLimits, Resizable, ResizableOrientation};

    let hits = Rc::new(RefCell::new(Vec::new()));
    let output = hits.clone();
    let limits = PanelLimits {
        min: 20.0,
        max: 80.0,
    };
    let split = Resizable::new(ResizableOrientation::Horizontal, 50.0, limits, limits).unwrap();
    let mut app =
        retained_app()
            .unwrap()
            .child(Button::new("Before"))
            .child(ScrollArea::new().child(ConsoleResizable::new(
                split,
                2,
                Combobox::new("Left 👩🏽‍💻").item("One"),
                fruit().on_select(move |i| output.borrow_mut().push(i)),
            )));
    app.handle_resize((85, 16));
    let row = CONTENT_START_ROW + 1;
    let column = |app: &Mikui, label: &str| {
        let text = screen(app);
        let line = text.lines().nth(usize::from(row)).unwrap();
        column_width(line.split_once(label).unwrap().0) as u16
    };
    let right = column(&app, "Fruit");
    click(&mut app, row);
    assert_eq!(field(&app).label, "Left 👩🏽‍💻");
    assert!(field(&app).open);
    assert_eq!(field(&app).scroll_area, app.app.focused_scroll_area());
    key(&mut app, KeyCode::Tab);
    assert!(matches!(
        app.selectables[app.app.selected_index()],
        Selectable::ResizeHandle(_)
    ));
    assert!(app.handle_resize_handle_key(KeyEvent::new(KeyCode::End, KeyModifiers::NONE)));
    let moved = column(&app, "Fruit");
    assert!(moved > right);
    mouse(&mut app, moved, row, true);
    mouse(&mut app, moved, row, false);
    assert_eq!(field(&app).label, "Fruit");
    assert!(field(&app).open);
    let id = field(&app).node;
    key(&mut app, KeyCode::Char('v'));
    let text = screen(&app);
    let result = text.lines().nth(usize::from(row + 1)).unwrap();
    assert_eq!(result.find(">  Avocado"), Some(usize::from(moved)));
    mouse(&mut app, moved, row + 1, true);
    mouse(&mut app, moved, row + 1, false);
    assert_eq!(*hits.borrow(), [2]);
    assert_eq!(field(&app).node, id);
    app.handle_enter();
    assert!(field(&app).open);
    click(&mut app, row + 1); // Outside the right pane's result window.
    assert!(!field(&app).open);
    assert_eq!(*hits.borrow(), [2]);
}

#[test]
fn closed_fields_leave_unrelated_input_to_the_session() {
    let mut app = retained_app()
        .unwrap()
        .child(Button::new("Before"))
        .child(fruit());
    app.handle_resize((80, 14));
    assert!(!mouse(&mut app, 5, CONTENT_START_ROW, true));
    assert!(!mouse(&mut app, 5, CONTENT_START_ROW, false));
    assert!(!app.combobox_event(&Event::Key(KeyEvent::new(
        KeyCode::Char('b'),
        KeyModifiers::NONE
    ))));
    let row = CONTENT_START_ROW + 1;
    assert!(mouse(&mut app, 5, row, true));
    assert!(mouse(&mut app, 5, row, false));
    key(&mut app, KeyCode::Char('b'));
    assert_eq!(field(&app).query, "b");
    assert!(!app.combobox_event(&Event::FocusLost));
    assert!(!field(&app).open);
    assert!(!app.combobox_event(&Event::Resize(40, 10)));
}

#[test]
fn confirmation_dispatches_the_live_remote_action_after_committing() {
    let mut app = retained_app()
        .unwrap()
        .child(fruit())
        .child(Button::new("After"));
    app.handle_resize((80, 14));
    let node = field(&app).node;
    let tree = app.core.tree_mut();
    let action = tree.actions_mut().register_remote();
    let NodeKind::Custom { mut props, .. } = tree.get(node).unwrap().kind.clone() else {
        unreachable!()
    };
    props["options"][2]["action"] = serde_json::json!(action);
    tree.set_custom_props(node, &props);
    tree.actions_mut().set_remote_hook(move |tree, fired| {
        assert_eq!(fired, action);
        let NodeKind::Custom { props, .. } = &tree.get(node).unwrap().kind else {
            unreachable!()
        };
        assert_eq!(props["value"], 2);
        assert_eq!(props["open"], false);
        tree.remove_node(node).unwrap();
    });
    app.build_layout();
    app.handle_enter();
    key(&mut app, KeyCode::Char('v'));
    key(&mut app, KeyCode::Enter);
    assert_eq!(app.selectables.len(), 1);
    assert_eq!(app.selectables[app.app.selected_index()].label(), "After");
}

#[test]
fn only_visible_enabled_fields_request_reporting() {
    let mut app = retained_app()
        .unwrap()
        .child(fruit().disabled(true))
        .child(fruit());
    for (size, visible) in [
        ((80, 5), true),
        ((80, 4), false), // Only the disabled field fits above the footer.
        ((5, 12), false),
        ((6, 12), true),
    ] {
        app.handle_resize(size);
        assert_eq!(app.combobox_visible(size), visible);
    }
}

fn pointer(kind: MouseEventKind, column: u16, row: u16) -> MouseEvent {
    MouseEvent {
        kind,
        column,
        row,
        modifiers: KeyModifiers::NONE,
    }
}

#[test]
fn menubar_popup_owns_covered_rows_and_controller_cannot_steal_a_field_gesture() {
    use mikui_core::{
        components::{Menubar, MenubarMenu},
        input::Key,
    };

    let mut app = retained_app()
        .unwrap()
        .child(Menubar::new("Commands").menu(MenubarMenu::new("File").item("Open")))
        .child(fruit())
        .child(Button::new("After"));
    app.handle_resize((80, 12));
    let row = CONTENT_START_ROW + 1;
    let down = pointer(MouseEventKind::Down(MouseButton::Left), 6, row);
    let up = pointer(MouseEventKind::Up(MouseButton::Left), 6, row);
    app.handle_navigation_key(&Key::Enter);
    assert!(app.menubar_popup_covers(row));
    app.handle_mouse(down);
    app.handle_mouse(up);
    assert!(app.selected_menubar().is_some());
    assert!(!app.menubar_popup_covers(row));

    app.handle_mouse(down);
    assert!(app.combobox.held_press());
    app.handle_navigation_key(&Key::Enter);
    assert!(!app.menubar_popup_covers(row));
    app.handle_mouse(up);
    app.handle_navigation_key(&Key::Down);
    assert!(field(&app).open);
    app.handle_mouse(pointer(
        MouseEventKind::Down(MouseButton::Left),
        6,
        CONTENT_START_ROW,
    ));
    assert!(!field(&app).open);
    assert!(!app.menubar_popup_covers(row));
}

#[test]
fn a_toast_over_the_release_cancels_the_field_press_without_retargeting() {
    use crate::toast::{ToastVariant, ToastViewport};
    let size = (80, 12);
    let mut app = retained_app()
        .unwrap()
        .child(fruit())
        .child(ToastViewport::default());
    app.handle_resize(size);
    let down = pointer(
        MouseEventKind::Down(MouseButton::Left),
        41,
        CONTENT_START_ROW,
    );
    let up = pointer(MouseEventKind::Up(MouseButton::Left), 41, CONTENT_START_ROW);
    app.handle_mouse(down);
    assert!(app.combobox.held_press());
    let stack = app.toasts();
    for title in ["cover", "newest"] {
        stack.borrow_mut().push(ToastVariant::Info, title, None);
    }
    app.interactive_frame(size).unwrap();
    assert!(app.toast.covers(up));
    app.handle_mouse(up);
    assert!(!app.combobox.held_press());
    assert!(!field(&app).open);
    app.handle_mouse(down);
    assert!(!app.combobox.held_press());
    app.handle_mouse(pointer(
        MouseEventKind::Up(MouseButton::Left),
        5,
        CONTENT_START_ROW,
    ));
    assert!(!field(&app).open);
    assert_eq!(stack.borrow().stack().active().len(), 2);
}

#[test]
fn popover_scopes_combobox_focus_and_outside_presses() {
    use mikui_core::components::Popover;
    let mut app = retained_app()
        .unwrap()
        .child(Combobox::new("Outside").item("Page"))
        .child(
            Popover::new("Show", "Settings")
                .child(Combobox::new("Locked").disabled(true))
                .child(fruit()),
        );
    app.handle_resize((80, 16));
    app.app.set_selected_index(1);
    app.handle_enter();
    assert_eq!(field(&app).label, "Fruit");
    app.handle_enter();
    key(&mut app, KeyCode::Esc);
    assert!(!field(&app).open);
    assert!(app.popovers.open());
    app.handle_enter();
    key(&mut app, KeyCode::Tab);
    assert!(!app.popovers.open());
    assert_eq!(app.app.selected_index(), 1);

    app.handle_enter();
    app.handle_enter();
    let outside = |app: &mut Mikui| {
        for kind in [
            MouseEventKind::Down(MouseButton::Left),
            MouseEventKind::Up(MouseButton::Left),
        ] {
            app.handle_mouse(pointer(kind, 6, CONTENT_START_ROW));
        }
    };
    outside(&mut app);
    assert!(app.popovers.open());
    assert!(!field(&app).open);
    outside(&mut app);
    assert!(!app.popovers.open());
    assert_eq!(app.app.selected_index(), 1);
    outside(&mut app);
    assert_eq!(app.open_combobox().unwrap().label, "Outside");
}

#[test]
fn combobox_click_cancels_the_outgoing_native_select() {
    let mut app = retained_app()
        .unwrap()
        .child(
            mikui_core::components::Select::native("Colour")
                .option("Blue")
                .option("Red")
                .selected(0)
                .on_change(|_| panic!("focus transfer committed the highlight")),
        )
        .child(fruit());
    app.handle_resize((40, 24));
    for code in [KeyCode::Enter, KeyCode::Down] {
        assert!(app.handle_native_select_key(KeyEvent::new(code, KeyModifiers::NONE)));
    }
    let expanded = screen(&app);
    assert!(expanded.contains("> Red"));
    let row = expanded
        .lines()
        .position(|line| line.contains("Find fruit"))
        .unwrap();
    click(&mut app, row as u16);
    assert!(field(&app).open);
    assert!(!screen(&app).contains("Red"));
    key(&mut app, KeyCode::BackTab);
    assert_eq!(app.app.selected_index(), 0);
    assert_eq!(app.selectables[0].label(), "Blue");
    assert!(!screen(&app).contains("Red"));
}
