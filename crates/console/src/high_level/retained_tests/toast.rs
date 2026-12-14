use super::*;
use crate::toast::{ToastPlacement, ToastTarget, ToastVariant, ToastViewport};
use crossterm::event::{MouseButton, MouseEvent, MouseEventKind};
use mikui_core::components::{AlertDialog, View};
use std::time::{Duration, Instant};

const SIZE: (u16, u16) = (80, 12);

fn press(app: &mut Mikui, c: char) -> bool {
    app.toast
        .key(KeyEvent::new(KeyCode::Char(c), KeyModifiers::NONE))
}

fn paint(app: &mut Mikui) -> Vec<String> {
    let size = app.app.last_terminal_size();
    let mut frame = frame(app, size);
    app.toast.paint(&mut frame, size);
    frame
        .rows
        .into_iter()
        .map(|line| {
            line.into_iter()
                .map(|span| span.content().clone())
                .collect()
        })
        .collect()
}

#[test]
fn shared_mount_tracks_visibility_placement_and_removal_without_reprojecting_siblings() {
    let core = mikui_core::components::Mikui::new()
        .child(Button::new("before"))
        .child(View::new().child(ToastViewport::default()))
        .child(TextField::new("after"));
    let tree = core.tree();
    let parent = tree.get(tree.root()).unwrap().children[1];
    let mount = tree.get(parent).unwrap().children[0];
    let mut app = Mikui::from_core(core).unwrap();
    app.retained_layout = Some(RetainedLayout::default());
    app.handle_resize(SIZE);
    app.app.set_selected_index(1);
    let selected = app.selectables[1].id();
    assert_eq!(app.layout.len(), 2);
    assert!(!press(&mut app, 'b'));
    app.toasts()
        .borrow_mut()
        .push(ToastVariant::Success, "Saved", None);
    assert_eq!(paint(&mut app)[0].trim(), "Success Saved");
    assert!(!app.toast.browsing());
    assert!(press(&mut app, 'b'));
    app.core.tree_mut().set_class(parent, "hidden").unwrap();
    app.build_layout();
    assert_eq!(app.retained_layout.as_ref().unwrap().work.reused, 2);
    assert!(!app.toast.mounted());
    assert!(!press(&mut app, 'x'));
    assert!(!paint(&mut app).join("").contains("Saved"));
    app.core.tree_mut().set_class(parent, "").unwrap();
    app.core
        .tree_mut()
        .set_custom_props(mount, &serde_json::json!({"placement": "bottom-right"}));
    app.build_layout();
    assert_eq!(paint(&mut app)[9].trim(), "Success Saved");
    assert!(press(&mut app, 'b'));
    app.core.tree_mut().remove_node(mount).unwrap();
    app.build_layout();
    assert!(!app.toast.has_controls());
    assert!(!app.toast.browsing());
    assert_eq!(app.selectables[app.app.selected_index()].id(), selected);
}

#[test]
fn retained_dismiss_restores_underlying_content_and_unchanged_frames_are_silent() {
    let mut app = retained_app()
        .unwrap()
        .child(Text::new(
            "This underlying line crosses the edge of the viewport",
        ))
        .child(ToastViewport::default());
    app.handle_resize(SIZE);
    let mut output = RetainedPresenter::new(Sink::default());
    app.render_retained(&mut output, SIZE).unwrap();
    let stack = app.toasts();
    stack.borrow_mut().push(ToastVariant::Info, "old", None);
    let new = stack.borrow_mut().push(ToastVariant::Warning, "new", None);
    assert_eq!(app.render_retained(&mut output, SIZE).unwrap(), 4);
    assert_eq!(app.render_retained(&mut output, SIZE).unwrap(), 0);
    assert!(press(&mut app, 'b'));
    assert!(press(&mut app, 'x'));
    assert_eq!(stack.borrow().stack().history()[0].id, new);
    let start = output.get_ref().bytes.len();
    app.render_retained(&mut output, SIZE).unwrap();
    let changed = patch(&output, start);
    assert!(changed.contains("> Info old"));
    assert!(changed.contains("edge of the viewport"));
    assert!(!changed.contains("\x1b[2J"));
}

#[test]
fn keyboard_controls_use_visible_ids_and_expiry_recovers_only_original_survivors() {
    let mut app = retained_app().unwrap().child(ToastViewport::default());
    app.handle_resize(SIZE);
    let now = Instant::now();
    let stack = app.toasts();
    let hidden = stack.borrow_mut().push(ToastVariant::Info, "hidden", None);
    let older = stack.borrow_mut().push(
        ToastVariant::Info,
        "older",
        Some(now + Duration::from_secs(2)),
    );
    let middle = stack
        .borrow_mut()
        .push(ToastVariant::Warning, "middle", Some(now));
    stack.borrow_mut().push(
        ToastVariant::Info,
        "newer",
        Some(now + Duration::from_secs(2)),
    );
    assert!(!paint(&mut app).join("").contains("hidden"));
    assert!(press(&mut app, 'b'));
    assert!(app
        .toast
        .key(KeyEvent::new(KeyCode::Down, KeyModifiers::NONE)));
    for kind in [KeyEventKind::Repeat, KeyEventKind::Release] {
        assert!(app.toast.key(KeyEvent::new_with_kind(
            KeyCode::Char('x'),
            KeyModifiers::NONE,
            kind
        )));
    }
    assert!(app
        .toast
        .key(KeyEvent::new(KeyCode::Char('x'), KeyModifiers::CONTROL)));
    assert!(press(&mut app, 'r'));
    assert!(press(&mut app, 'm'));
    assert_eq!(stack.borrow().stack().unread_count(), 3);
    assert!(stack.borrow().stack().active()[2].minimised);
    assert_eq!(stack.borrow_mut().expire(now), 1);
    assert_eq!(stack.borrow().stack().history()[0].id, middle);
    assert!(paint(&mut app)[2].contains("> Info older"));
    assert!(press(&mut app, 'x'));
    assert_eq!(stack.borrow().stack().history()[0].id, older);
    // Expire the last original row before repaint. A newly arrived toast
    // must not get the cursor or a delayed action for the previous ID.
    stack.borrow_mut().apply(ToastTarget::Dismiss(hidden));
    stack
        .borrow_mut()
        .push(ToastVariant::Info, "replacement", None);
    assert_eq!(stack.borrow_mut().expire(now + Duration::from_secs(2)), 1);
    assert_eq!(paint(&mut app)[0].trim(), "Info replacement");
    assert!(!press(&mut app, 'x'));
    assert_eq!(stack.borrow().next_deadline(), None);
}

#[test]
fn a_clipped_or_blurred_press_cannot_fire_after_reentry() {
    let mut app = retained_app()
        .unwrap()
        .child(ToastViewport::new(ToastPlacement::BottomRight));
    app.handle_resize(SIZE);
    app.toasts()
        .borrow_mut()
        .push(ToastVariant::Info, "row", None);
    let pointer = |kind| MouseEvent {
        kind,
        column: 56,
        row: 10,
        modifiers: KeyModifiers::NONE,
    };
    for blur in [true, false] {
        paint(&mut app);
        assert!(press(&mut app, 'b'));
        app.toast
            .mouse(pointer(MouseEventKind::Down(MouseButton::Left)));
        if blur {
            app.toast.set_focused(false);
            app.toast.set_focused(true);
        } else {
            app.handle_resize((27, 8));
            paint(&mut app);
            assert!(!app.toast.has_controls());
            app.handle_resize(SIZE);
        }
        paint(&mut app);
        app.toast
            .mouse(pointer(MouseEventKind::Up(MouseButton::Left)));
        assert!(!app.toast.browsing());
        assert_eq!(app.toasts().borrow().stack().active().len(), 1);
    }
}

#[test]
fn open_dialog_owns_input_even_on_the_full_layout_fallback() {
    let mut app = retained_app()
        .unwrap()
        .child(AlertDialog::new("Delete"))
        .child(ToastViewport::default());
    app.handle_resize(SIZE);
    let mut output = RetainedPresenter::new(Sink::default());
    app.toasts()
        .borrow_mut()
        .push(ToastVariant::Info, "row", None);
    app.render_retained(&mut output, SIZE).unwrap();
    assert!(app.toast.has_controls());
    app.handle_enter();
    app.render_retained(&mut output, SIZE).unwrap();
    assert!(!app.toast.has_controls());
    assert!(!press(&mut app, 'b'));
    app.close_selected_alert_dialog();
    app.render_retained(&mut output, SIZE).unwrap();
    assert!(press(&mut app, 'b'));
    assert!(!app
        .toast
        .key(KeyEvent::new(KeyCode::BackTab, KeyModifiers::SHIFT)));
    assert!(!app.toast.browsing());
}

#[test]
fn unicode_titles_are_sanitized_and_whole_controls_fit_the_reserved_cells() {
    let mut app = retained_app().unwrap().child(ToastViewport::default());
    app.toasts().borrow_mut().push(
        ToastVariant::Info,
        "界👩‍💻e\u{301}\n\x1b[2J界界界界界界界界界",
        None,
    );
    for size in [(0, 0), (1, 1), (80, 3), (27, 4), (28, 4), SIZE] {
        app.handle_resize(size);
        let lines = paint(&mut app);
        assert_eq!(app.toast.has_controls(), size.0 >= 28 && size.1 >= 4);
        if app.toast.has_controls() {
            assert!(lines[0].contains("界👩‍💻e\u{301}"));
            assert!(!lines[0].chars().any(char::is_control));
            assert!(column_width(&lines[0]) < size.0 as usize);
            assert!(lines[1].trim_end().ends_with("X Dismiss"));
        }
    }
}

#[test]
fn compact_unicode_title_keeps_dismiss_aligned_with_its_hit_target() {
    let mut app = retained_app().unwrap().child(ToastViewport::default());
    app.handle_resize((28, 4));
    let stack = app.toasts();
    let id = stack
        .borrow_mut()
        .push(ToastVariant::Info, "e\u{301}界👩🏽‍💻a界", None);
    stack.borrow_mut().apply(ToastTarget::ToggleMinimise(id));

    // The last wide glyph cannot fit in the one cell before the controls.
    let lines = paint(&mut app);
    let (prefix, _) = lines[0].split_once("[X]").unwrap();
    assert!(prefix.ends_with("e\u{301}界👩🏽‍💻a [R] [M] "));
    assert_eq!(column_width(prefix), 23);
    for kind in [
        MouseEventKind::Down(MouseButton::Left),
        MouseEventKind::Up(MouseButton::Left),
    ] {
        app.toast.mouse(MouseEvent {
            kind,
            column: 23,
            row: 0,
            modifiers: KeyModifiers::NONE,
        });
    }
    assert_eq!(stack.borrow().stack().history()[0].id, id);
}

#[test]
fn a_covered_control_cannot_recover_its_press_when_the_cover_expires() {
    let mut app = retained_app().unwrap().child(ToastViewport::default());
    app.handle_resize(SIZE);
    let stack = app.toasts();
    for message in ["oldest", "middle", "newest"] {
        stack.borrow_mut().push(ToastVariant::Info, message, None);
    }
    let pointer = |kind| MouseEvent {
        kind,
        column: 56,
        row: 5,
        modifiers: KeyModifiers::NONE,
    };
    assert!(paint(&mut app)[4].contains("oldest"));
    app.toast
        .mouse(pointer(MouseEventKind::Down(MouseButton::Left)));
    let now = Instant::now();
    stack
        .borrow_mut()
        .push(ToastVariant::Info, "cover", Some(now));
    assert!(paint(&mut app)[4].contains("middle"));
    assert_eq!(stack.borrow_mut().expire(now), 1);
    assert!(paint(&mut app)[4].contains("oldest"));
    app.toast
        .mouse(pointer(MouseEventKind::Up(MouseButton::Left)));
    assert_eq!(stack.borrow().stack().active().len(), 3);
    app.toast
        .mouse(pointer(MouseEventKind::Down(MouseButton::Left)));
    app.toast
        .mouse(pointer(MouseEventKind::Up(MouseButton::Left)));
    assert_eq!(stack.borrow().stack().history()[0].message, "oldest");
}

#[test]
fn blur_survives_suspension_and_gain_requires_fresh_input() {
    let mut app = retained_app().unwrap().child(ToastViewport::default());
    app.handle_resize(SIZE);
    app.toasts()
        .borrow_mut()
        .push(ToastVariant::Info, "saved", None);
    paint(&mut app);
    assert!(press(&mut app, 'b'));
    app.toast.set_focused(false);
    app.toast.suspend();
    assert!(app.toast.needs_focus_events());
    paint(&mut app);
    assert!(!press(&mut app, 'b'));
    let pointer = |kind| MouseEvent {
        kind,
        column: 56,
        row: 1,
        modifiers: KeyModifiers::NONE,
    };
    app.toast
        .mouse(pointer(MouseEventKind::Down(MouseButton::Left)));
    app.toast.set_focused(true);
    app.toast
        .mouse(pointer(MouseEventKind::Up(MouseButton::Left)));
    assert_eq!(app.toasts().borrow().stack().active().len(), 1);
    assert!(!press(&mut app, 'x'));
    assert!(press(&mut app, 'b'));
}

#[test]
fn only_a_mounted_viewport_starts_focus_reporting() {
    let mut app = retained_app().unwrap().child(ToastViewport::default());
    app.toast.set_focused(false);
    assert!(!app.toast.needs_focus_events());
    app.handle_resize(SIZE);
    assert!(app.toast.needs_focus_events());
    app.toast.set_focused(false);
    app.toast.mount(app.core.tree(), None);
    assert!(app.toast.needs_focus_events());
    app.toast.set_focused(true);
    assert!(!app.toast.needs_focus_events());
}

#[test]
fn toast_blocks_covered_triggers_and_keeps_controller_focus_in_the_nested_bar() {
    use mikui_core::{
        components::{Menubar, MenubarMenu},
        input::Key,
    };

    for retained in [false, true] {
        let mut app = Mikui::new()
            .unwrap()
            .child(
                ScrollArea::new()
                    .child(Menubar::new("Commands").menu(MenubarMenu::new("File").item("Open"))),
            )
            .child(Button::new("Next"))
            .child(ToastViewport::default());
        app.retained_layout = retained.then(RetainedLayout::default);
        let size = (36, 12);
        app.handle_resize(size);
        app.sync_focused_scroll_area();
        let area = app.app.focused_scroll_area();
        assert!(area.is_some());
        let stack = app.toasts();
        for title in ["over trigger", "newest"] {
            stack.borrow_mut().push(ToastVariant::Info, title, None);
        }
        app.interactive_frame(size).unwrap();
        // The second card's title covers the trigger, even outside a control.
        assert!(app.toast.mouse(MouseEvent {
            kind: MouseEventKind::Down(MouseButton::Left),
            column: 5,
            row: CONTENT_START_ROW,
            modifiers: KeyModifiers::NONE,
        }));
        assert!(press(&mut app, 'b'));
        app.handle_navigation_key(&Key::Tab);
        app.handle_navigation_key(&Key::Enter);
        assert!(app.selected_menubar().is_some());
        app.interactive_frame(size).unwrap();
        assert!(app.toast.browsing());
        assert!(app
            .toast
            .key(KeyEvent::new(KeyCode::Esc, KeyModifiers::NONE)));
        app.handle_navigation_key(&Key::Enter);
        app.interactive_frame(size).unwrap();
        assert!(!app.toast.has_controls());
        assert!(!press(&mut app, 'b'));
        app.handle_navigation_key(&Key::Escape);
        app.interactive_frame(size).unwrap();
        assert!(app.toast.has_controls());
        assert_eq!(app.app.focused_scroll_area(), area);
    }
}
