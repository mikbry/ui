use super::*;
use mikui_core::components::View;
use mikui_core::headless::{PanelLimits, Resizable, ResizableOrientation};

fn split(orientation: ResizableOrientation, rows: u16) -> ConsoleResizable {
    let model = Resizable::new(
        orientation,
        50.0,
        PanelLimits {
            min: 20.0,
            max: 80.0,
        },
        PanelLimits {
            min: 30.0,
            max: 65.0,
        },
    )
    .unwrap();
    ConsoleResizable::new(
        model,
        rows,
        View::new()
            .child(Text::new("Left 👩‍💻 description\x1b"))
            .child(TextField::new("keep")),
        Text::new("Right pane"),
    )
}

fn row(frame: &StyledFrame, row: usize) -> String {
    frame.rows[row]
        .iter()
        .map(|span| span.content().as_str())
        .collect()
}

fn focus_handle(app: &mut Mikui) -> NodeId {
    let (index, node) = app
        .selectables
        .iter()
        .enumerate()
        .find_map(|(index, item)| match item {
            Selectable::ResizeHandle(handle) => Some((index, handle.node)),
            _ => None,
        })
        .unwrap();
    app.app.set_selected_index(index);
    node
}

fn press(app: &mut Mikui, code: KeyCode) -> bool {
    app.handle_resize_handle_key(KeyEvent::new(code, KeyModifiers::NONE))
}

#[test]
fn horizontal_geometry_focus_constraints_and_events_use_the_retained_route() {
    let events = Rc::new(Cell::new(0));
    let observed = events.clone();
    let mut app = retained_app()
        .unwrap()
        .child(Button::new("Before"))
        .child(
            split(ResizableOrientation::Horizontal, 3)
                .on_resize(move || observed.set(observed.get() + 1)),
        )
        .child(Button::new("After"));
    let size = (45, 14);
    app.handle_resize(size);
    assert!(
        !press(&mut app, KeyCode::Right),
        "a neighboring control has focus"
    );
    let handle = focus_handle(&mut app);
    let initial = row(&frame(&app, size), 3);
    assert_eq!(column_width(initial.split_once('║').unwrap().0), 22);
    assert!(initial.contains("Right pane"));
    assert!(!initial.contains('\x1b'));

    assert!(!press(&mut app, KeyCode::Down));
    assert!(!app.handle_resize_handle_key(KeyEvent::new(KeyCode::Right, KeyModifiers::SHIFT)));
    assert!(!app.handle_resize_handle_key(KeyEvent::new_with_kind(
        KeyCode::Right,
        KeyModifiers::NONE,
        KeyEventKind::Release,
    )));
    assert_eq!(events.get(), 0);

    let mut presenter = RetainedPresenter::new(Sink::default());
    app.render_retained(&mut presenter, size).unwrap();
    let start = presenter.get_ref().bytes.len();
    assert!(press(&mut app, KeyCode::End));
    assert_eq!(
        ConsoleResizable::sizes(app.core.tree(), handle),
        Some([70.0, 30.0])
    );
    let resized = row(&frame(&app, size), 3);
    assert_eq!(column_width(resized.split_once('║').unwrap().0), 30);
    assert!(app.render_retained(&mut presenter, size).unwrap() > 0);
    let changed = patch(&presenter, start);
    assert!(
        !changed.contains("Before") && !changed.contains("After") && !changed.contains("\x1b[2J")
    );
    assert!(press(&mut app, KeyCode::Right));
    assert_eq!(app.render_retained(&mut presenter, size).unwrap(), 0);
    assert_eq!(events.get(), 1);
    assert!(press(&mut app, KeyCode::Home));
    assert!(app.handle_resize_handle_key(KeyEvent::new_with_kind(
        KeyCode::Right,
        KeyModifiers::NONE,
        KeyEventKind::Repeat,
    )));
    assert_eq!(
        ConsoleResizable::sizes(app.core.tree(), handle),
        Some([40.0, 60.0])
    );
    assert_eq!(events.get(), 3);

    let action_node = app.core.tree().get(handle).unwrap().children[2];
    let NodeKind::Button(button) = &app.core.tree().get(action_node).unwrap().kind else {
        panic!("resize event should have a tree-owned action");
    };
    let action = button.on_press.unwrap();
    app.core.tree_mut().remove_node(handle).unwrap();
    app.build_layout();
    assert!(!app.core.tree().actions().contains(action));
    assert!(!press(&mut app, KeyCode::End));
    assert_eq!(events.get(), 3);
}

#[test]
fn horizontal_split_pads_to_the_divider_without_splitting_a_grapheme() {
    let model = Resizable::new(
        ResizableOrientation::Horizontal,
        50.0,
        PanelLimits::default(),
        PanelLimits::default(),
    )
    .unwrap();
    let mut app = retained_app().unwrap().child(ConsoleResizable::new(
        model,
        1,
        Text::new("a\u{fe0f}👩‍💻"),
        Text::new("R"),
    ));

    // The renderer counts a non-emoji base with a selector as one column.
    // Leave the next cell blank until the whole two-column emoji fits.
    for (width, expected) in [(9, "  a\u{fe0f} ║R "), (11, "  a\u{fe0f}👩‍💻║R  ")] {
        let size = (width, 7);
        app.handle_resize(size);
        focus_handle(&mut app);
        assert_eq!(row(&frame(&app, size), 2), expected);
    }
}

#[test]
fn vertical_reflow_keeps_the_split_and_descendant_state_through_tiny_viewports() {
    let mut app = retained_app()
        .unwrap()
        .child(split(ResizableOrientation::Vertical, 9));
    let size = (44, 13);
    app.handle_resize(size);
    let field = app.selectables[0].id();
    app.handle_enter();
    app.apply_text_field_editing_key(KeyEvent::new(KeyCode::End, KeyModifiers::NONE));
    app.apply_text_field_editing_key(KeyEvent::new(KeyCode::Char('!'), KeyModifiers::NONE));
    app.stop_editing();

    let handle = focus_handle(&mut app);
    assert_eq!(row(&frame(&app, size), 6), format!("  {}", "═".repeat(40)));
    assert!(!press(&mut app, KeyCode::Left));
    assert!(press(&mut app, KeyCode::Down));
    assert!(press(&mut app, KeyCode::Down));
    assert_eq!(row(&frame(&app, size), 7), format!("  {}", "═".repeat(40)));

    app.handle_resize((30, 8));
    assert_eq!(
        app.selectables[app.app.selected_index()].id(),
        components_id(handle)
    );
    assert_eq!(
        row(&frame(&app, (30, 8)), 4),
        format!("  {}", "═".repeat(26))
    );
    app.handle_resize((3, 3));
    assert!(app.has_resizable);
    assert!(app.selectables.is_empty());
    assert!(!press(&mut app, KeyCode::Up));
    app.handle_resize(size);
    assert_eq!(focus_handle(&mut app), handle);
    assert_eq!(
        ConsoleResizable::sizes(app.core.tree(), handle),
        Some([60.0, 40.0])
    );
    assert_eq!(app.selectables[0].id(), field);
    let output = frame(&app, size);
    let pane = row(&output, 4);
    assert!(pane.contains("keep!"), "{pane:?}, {:?}", app.selectables[0]);

    let action_node = app.core.tree().get(handle).unwrap().children[0];
    app.core.tree_mut().remove_node(handle).unwrap();
    app.build_layout();
    assert!(!app.has_resizable);
    assert!(app.core.tree().get(action_node).is_none());
    assert!(!press(&mut app, KeyCode::End));
}

fn components_id(node: NodeId) -> crate::components::SelectableId {
    crate::components::SelectableId::Node(node)
}

#[test]
fn horizontal_scroll_window_registers_one_handle_and_clips_pane_controls() {
    let mut app = retained_app()
        .unwrap()
        .child(ScrollArea::new().child(split(ResizableOrientation::Horizontal, 10)));
    app.handle_resize((7, 7));
    let handle = focus_handle(&mut app);
    assert_eq!(
        app.selectables
            .iter()
            .filter(|s| s.id() == components_id(handle))
            .count(),
        1
    );
    assert_eq!(column_width(&row(&frame(&app, (7, 7)), 2)), 5);
    assert!(!app
        .selectables
        .iter()
        .any(|s| matches!(s, Selectable::TextField(_))));
    app.sync_focused_scroll_area();
    app.app.scroll_page_down();
    app.build_layout();
    assert!(app
        .selectables
        .iter()
        .any(|s| matches!(s, Selectable::TextField(_))));
    assert!(press(&mut app, KeyCode::End));
    assert_eq!(
        app.selectables[app.app.selected_index()].id(),
        components_id(handle)
    );
}

#[test]
fn vertical_paged_divider_keeps_focus_when_it_crosses_a_page_boundary() {
    let mut app = retained_app()
        .unwrap()
        .child(ScrollArea::new().child(split(ResizableOrientation::Vertical, 9)));
    app.handle_resize((40, 8));
    let handle = focus_handle(&mut app);
    app.sync_focused_scroll_area();
    assert_eq!(app.app.scroll_page(), 0);
    assert!(press(&mut app, KeyCode::End));
    assert_eq!(app.app.scroll_page(), 1);
    assert_eq!(
        app.selectables[app.app.selected_index()].id(),
        components_id(handle)
    );
    assert!(row(&frame(&app, (40, 8)), 2).contains('═'));

    app.handle_resize((40, 10));
    assert_eq!(app.app.scroll_page(), 0);
    assert_eq!(
        app.selectables[app.app.selected_index()].id(),
        components_id(handle)
    );
    assert!(press(&mut app, KeyCode::Home));
    assert_eq!(
        ConsoleResizable::sizes(app.core.tree(), handle),
        Some([35.0, 65.0])
    );
}

#[test]
fn viewport_clipped_scroll_split_cannot_receive_resize_keys() {
    for new_app in [Mikui::new, retained_app] {
        let events = Rc::new(Cell::new(0));
        let observed = events.clone();
        let mut app = new_app()
            .unwrap()
            .child(Button::new("First"))
            .child(Button::new("Second"))
            .child(Button::new("Third"))
            .child(Button::new("Fourth"))
            .child(
                ScrollArea::new().child(
                    split(ResizableOrientation::Vertical, 9)
                        .on_resize(move || observed.set(observed.get() + 1)),
                ),
            );
        app.handle_resize((80, 24));
        let handle = focus_handle(&mut app);

        let size = (80, 7);
        app.handle_resize(size);
        let output = frame(&app, size);
        assert!(row(&output, 5).contains("Fourth"));
        assert!(!row(&output, 6).contains("Resize"));
        assert_eq!(app.selectables.len(), 4);
        assert!(!press(&mut app, KeyCode::Home));
        assert_eq!(events.get(), 0);
        assert_eq!(
            ConsoleResizable::sizes(app.core.tree(), handle),
            Some([50.0, 50.0])
        );

        app.handle_resize((80, 24));
        assert_eq!(focus_handle(&mut app), handle);
        assert!(press(&mut app, KeyCode::Home));
        assert_eq!(events.get(), 1);
    }
}

#[test]
fn long_scroll_area_leaves_room_for_the_following_vertical_split() {
    for new_app in [Mikui::new, retained_app] {
        let mut area = ScrollArea::new();
        for i in 0..30 {
            area = area.child(Button::new(format!("Row {i}")));
        }
        let mut app = new_app()
            .unwrap()
            .child(area)
            .child(split(ResizableOrientation::Vertical, 7));
        let size = (80, 24);
        app.handle_resize(size);
        let handle = focus_handle(&mut app);
        let output = frame(&app, size);
        assert!(row(&output, 13).contains("Row 11"));
        assert!(row(&output, 14).contains("[1/3]"));
        assert_eq!(row(&output, 18), format!("  {}", "═".repeat(76)));
        assert!(row(&output, 19).contains("Right pane"));
        assert!(press(&mut app, KeyCode::End));
        assert_eq!(
            ConsoleResizable::sizes(app.core.tree(), handle),
            Some([70.0, 30.0])
        );
        assert!(row(&frame(&app, size), 19).contains('═'));
    }
}

#[test]
fn collapsed_pane_controls_leave_focus_and_return_with_the_same_identity() {
    let model = Resizable::new(
        ResizableOrientation::Horizontal,
        50.0,
        PanelLimits::default(),
        PanelLimits::default(),
    )
    .unwrap();
    let mut app = retained_app().unwrap().child(ConsoleResizable::new(
        model,
        2,
        Button::new("primary"),
        Button::new("secondary"),
    ));
    let size = (31, 8);
    app.handle_resize(size);
    let primary = app.selectables[0].id();
    let secondary = app.selectables[2].id();
    let divider = focus_handle(&mut app);
    assert!(press(&mut app, KeyCode::Home));
    assert_eq!(
        ConsoleResizable::sizes(app.core.tree(), divider),
        Some([0.0, 100.0])
    );
    assert_eq!(app.selectables.len(), 2);
    assert_eq!(app.selectables[1].id(), secondary);
    assert!(row(&frame(&app, size), 2).starts_with("  ║"));
    assert!(press(&mut app, KeyCode::End));
    assert_eq!(
        ConsoleResizable::sizes(app.core.tree(), divider),
        Some([100.0, 0.0])
    );
    assert_eq!(app.selectables.len(), 2);
    assert_eq!(app.selectables[0].id(), primary);
    assert_eq!(
        app.selectables[app.app.selected_index()].id(),
        components_id(divider)
    );
}
