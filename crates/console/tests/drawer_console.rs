use crossterm::event::{KeyCode, KeyEvent, KeyEventKind, KeyModifiers};
use mikui_console::drawer_console::{ConsoleDrawer, DrawerConsoleKeyOutcome};
use mikui_core::{
    geometry::{Point, Rect, Size},
    headless::{Dialog, DialogCloseReason, DialogCloseRequest, DialogOpenReason},
    overlay::{OverlayStack, Side},
};
use mikui_runtime::{AppTree, ButtonVariant as TreeButtonVariant, NodeId, NodeKind};

fn n(index: u32) -> NodeId {
    NodeId::from_raw(index, 0)
}
fn key(code: KeyCode) -> KeyEvent {
    KeyEvent::new(code, KeyModifiers::NONE)
}
fn host() -> DialogOpenReason {
    DialogOpenReason::Programmatic { return_focus: None }
}
fn rect() -> Rect {
    Rect::new(Point::ZERO, Size::new(80.0, 24.0))
}

#[test]
fn shared_lifecycle_actual_opener_live_controls_and_fresh_keyboard() {
    let mut drawer = ConsoleDrawer::new(n(100)).extent(8.0);
    let mut stack = OverlayStack::new();
    assert!(drawer
        .open(
            &mut stack,
            (80, 24),
            DialogOpenReason::Trigger(n(9)),
            vec![n(1)],
            |id| id != n(9)
        )
        .is_none());
    let opened = drawer
        .open(
            &mut stack,
            (80, 24),
            DialogOpenReason::Trigger(n(10)),
            vec![n(1), n(2), n(1)],
            |_| true,
        )
        .unwrap();
    assert_eq!(opened.focus, n(1));
    assert_eq!(stack.top_owned(), &[n(1), n(2)]);
    assert!(drawer
        .open(&mut stack, (60, 20), host(), vec![], |_| true)
        .is_none());
    assert_eq!(stack.top().unwrap().trigger, Some(n(10)));
    drawer.key(&mut stack, key(KeyCode::BackTab), |_| true);
    assert_eq!(drawer.focus(), Some(n(2)));
    for kind in [KeyEventKind::Repeat, KeyEventKind::Release] {
        for code in [
            KeyCode::Tab,
            KeyCode::Enter,
            KeyCode::Char(' '),
            KeyCode::Esc,
        ] {
            let result = drawer.key(
                &mut stack,
                KeyEvent::new_with_kind(code, KeyModifiers::NONE, kind),
                |_| true,
            );
            assert!(result.consumed);
            assert_eq!(result.activate, None);
            assert_eq!(result.closed, None);
            assert_eq!(drawer.focus(), Some(n(2)));
        }
    }
    for modifiers in [
        KeyModifiers::CONTROL,
        KeyModifiers::ALT,
        KeyModifiers::SHIFT,
    ] {
        assert_eq!(
            drawer
                .key(&mut stack, KeyEvent::new(KeyCode::Enter, modifiers), |_| {
                    true
                })
                .activate,
            None
        );
    }
    assert_eq!(
        drawer
            .key(&mut stack, key(KeyCode::Char(' ')), |_| true)
            .activate,
        Some(n(2))
    );
    assert!(drawer.is_open()); // Ordinary content activation never closes.
    drawer.key(
        &mut stack,
        KeyEvent::new(KeyCode::Tab, KeyModifiers::SHIFT),
        |_| true,
    );
    assert_eq!(drawer.focus(), Some(n(1)));
    let closed = drawer
        .key(&mut stack, key(KeyCode::Esc), |_| true)
        .closed
        .unwrap();
    assert_eq!(closed.reason, DialogCloseReason::Escape);
    assert_eq!(closed.refocus, Some(n(10)));
    assert!(stack.is_empty());
    assert_eq!(drawer.focus(), None);
    for kind in [KeyEventKind::Repeat, KeyEventKind::Release] {
        assert!(
            drawer
                .key(
                    &mut stack,
                    KeyEvent::new_with_kind(KeyCode::Esc, KeyModifiers::NONE, kind),
                    |_| true
                )
                .consumed
        );
    }
    assert!(
        !drawer
            .key(
                &mut stack,
                KeyEvent::new_with_kind(KeyCode::Esc, KeyModifiers::NONE, KeyEventKind::Release),
                |_| true
            )
            .consumed
    );
    assert_eq!(
        drawer.key(&mut stack, key(KeyCode::Enter), |_| true),
        DrawerConsoleKeyOutcome::default()
    );
    assert!(drawer
        .close(&mut stack, DialogCloseRequest::Escape, |_| true)
        .is_none());
}

#[test]
fn activation_tail_stays_owned_after_explicit_close_and_reopen() {
    let mut drawer = ConsoleDrawer::new(n(100));
    let mut stack = OverlayStack::new();
    drawer
        .open(&mut stack, (80, 24), host(), vec![n(1)], |_| true)
        .unwrap();
    assert_eq!(
        drawer
            .key(&mut stack, key(KeyCode::Enter), |_| true)
            .activate,
        Some(n(1))
    );
    drawer
        .close(&mut stack, DialogCloseRequest::CloseControl(n(1)), |_| true)
        .unwrap();
    let repeat = KeyEvent::new_with_kind(KeyCode::Enter, KeyModifiers::NONE, KeyEventKind::Repeat);
    assert!(drawer.key(&mut stack, repeat, |_| true).consumed);
    drawer
        .open(&mut stack, (80, 24), host(), vec![n(2)], |_| true)
        .unwrap();
    let result = drawer.key(&mut stack, repeat, |_| true);
    assert!(result.consumed && result.activate.is_none());
    assert_eq!(
        drawer
            .key(&mut stack, key(KeyCode::Enter), |_| true)
            .activate,
        Some(n(2))
    );
    drawer.close(&mut stack, DialogCloseRequest::Unmount, |_| true);
}

#[test]
fn refresh_repairs_live_cursor_empty_fallback_invalid_bounds_and_cleanup() {
    let mut drawer = ConsoleDrawer::new(n(100));
    let mut stack = OverlayStack::new();
    assert!(drawer
        .open(&mut stack, (0, 24), host(), vec![], |_| true)
        .is_none());
    drawer
        .open(&mut stack, (80, 24), host(), vec![n(1), n(2)], |_| true)
        .unwrap();
    drawer.key(&mut stack, key(KeyCode::Tab), |_| true);
    assert!(drawer.refresh(&mut stack, (60, 20), vec![n(1), n(2)], |_| true));
    assert_eq!(drawer.focus(), Some(n(2)));
    assert!(!drawer.refresh(&mut stack, (0, 20), vec![], |_| true));
    assert_eq!(stack.top_rect().unwrap().size, Size::new(60.0, 20.0));
    assert_eq!(
        drawer
            .key(&mut stack, key(KeyCode::Enter), |id| id != n(2))
            .activate,
        Some(n(1))
    );
    assert!(drawer.refresh(&mut stack, (60, 20), vec![n(2)], |_| false));
    assert_eq!(drawer.focus(), Some(n(100)));
    for code in [
        KeyCode::Tab,
        KeyCode::BackTab,
        KeyCode::Enter,
        KeyCode::Char(' '),
    ] {
        assert_eq!(drawer.key(&mut stack, key(code), |_| true).activate, None);
        assert_eq!(drawer.focus(), Some(n(100)));
    }
    assert_eq!(
        drawer
            .close(&mut stack, DialogCloseRequest::Unmount, |_| true)
            .unwrap()
            .refocus,
        None
    );
    let mut bytes = vec![];
    drawer.paint(&stack, &mut bytes, &["stale"]).unwrap();
    assert!(bytes.is_empty());
    assert!(stack.is_empty());
    drawer
        .open(&mut stack, (80, 24), host(), vec![n(3)], |_| true)
        .unwrap();
    assert_eq!(drawer.focus(), Some(n(3)));
}

#[test]
fn mixed_dialog_stack_coverage_and_parent_anchor_invalidation() {
    let mut drawer = ConsoleDrawer::new(n(100));
    let mut stack = OverlayStack::new();
    drawer
        .open(
            &mut stack,
            (80, 24),
            DialogOpenReason::Trigger(n(9)),
            vec![n(1)],
            |_| true,
        )
        .unwrap();
    let mut dialog = Dialog::new(n(200));
    dialog
        .open(
            &mut stack,
            DialogOpenReason::Trigger(n(1)),
            rect(),
            vec![n(2)],
            |_| true,
        )
        .unwrap();
    assert_eq!(
        drawer.key(&mut stack, key(KeyCode::Esc), |_| true),
        DrawerConsoleKeyOutcome::default()
    );
    assert!(drawer
        .close(&mut stack, DialogCloseRequest::CloseControl(n(1)), |_| true)
        .is_none());
    let mut bytes = vec![];
    drawer.paint(&stack, &mut bytes, &["covered"]).unwrap();
    assert!(bytes.is_empty());
    assert!(drawer.refresh(&mut stack, (60, 20), vec![], |_| true));
    assert_eq!(stack.top_node(), Some(n(200)));
    assert_eq!(
        dialog
            .close(&mut stack, DialogCloseRequest::Escape, |_| true)
            .unwrap()
            .refocus,
        None
    );
    assert!(drawer
        .key(&mut stack, key(KeyCode::Esc), |_| true)
        .closed
        .is_some());
    assert!(stack.is_empty());

    drawer
        .open(&mut stack, (80, 24), host(), vec![n(1)], |_| true)
        .unwrap();
    dialog
        .open(
            &mut stack,
            DialogOpenReason::Trigger(n(1)),
            rect(),
            vec![n(2)],
            |_| true,
        )
        .unwrap();
    assert_eq!(
        drawer
            .close(&mut stack, DialogCloseRequest::Unmount, |_| true)
            .unwrap()
            .refocus,
        None
    );
    dialog.refresh(&mut stack, rect(), vec![n(2)], |_| true);
    assert_eq!(
        dialog
            .close(&mut stack, DialogCloseRequest::Escape, |_| true)
            .unwrap()
            .refocus,
        None
    );
    assert!(stack.is_empty());
}

#[test]
fn exact_generational_eligibility_and_disabled_restoration() {
    let mut tree = AppTree::new();
    let opener = tree
        .push_button_with_disabled(
            tree.root(),
            "Open",
            TreeButtonVariant::Primary,
            "",
            None,
            false,
        )
        .unwrap();
    let close = tree
        .push_button_with_disabled(
            tree.root(),
            "Close",
            TreeButtonVariant::Primary,
            "",
            None,
            false,
        )
        .unwrap();
    let eligible = |tree: &AppTree, id| matches!(tree.get(id).map(|node| &node.kind), Some(NodeKind::Button(props)) if !props.disabled);
    let mut drawer = ConsoleDrawer::new(n(100));
    let mut stack = OverlayStack::new();
    drawer
        .open(
            &mut stack,
            (80, 24),
            DialogOpenReason::Trigger(opener),
            vec![close],
            |id| eligible(&tree, id),
        )
        .unwrap();
    tree.remove_node(close).unwrap();
    let replacement = tree
        .push_button_with_disabled(
            tree.root(),
            "Replacement",
            TreeButtonVariant::Primary,
            "",
            None,
            false,
        )
        .unwrap();
    assert_ne!(replacement, close);
    assert!(drawer
        .close(&mut stack, DialogCloseRequest::Confirm(close), |id| {
            eligible(&tree, id)
        })
        .is_none());
    assert_eq!(
        drawer
            .key(&mut stack, key(KeyCode::Enter), |id| eligible(&tree, id))
            .activate,
        None
    );
    drawer.refresh(&mut stack, (80, 24), vec![replacement], |id| {
        eligible(&tree, id)
    });
    assert_eq!(drawer.focus(), Some(replacement));
    let NodeKind::Button(props) = &mut tree.get_mut(opener).unwrap().kind else {
        unreachable!()
    };
    props.disabled = true;
    assert_eq!(
        drawer
            .close(&mut stack, DialogCloseRequest::Confirm(replacement), |id| {
                eligible(&tree, id)
            })
            .unwrap()
            .refocus,
        None
    );
}

#[test]
fn four_edges_clip_cells_sanitize_controls_and_propagate_output_failure() {
    for (side, origin, size) in [
        (Side::Top, (0, 0), (8, 3)),
        (Side::Bottom, (0, 3), (8, 3)),
        (Side::Left, (0, 0), (3, 6)),
        (Side::Right, (5, 0), (3, 6)),
    ] {
        let mut drawer = ConsoleDrawer::new(n(100)).side(side).extent(3.0);
        let mut stack = OverlayStack::new();
        drawer
            .open(&mut stack, (8, 6), host(), vec![], |_| true)
            .unwrap();
        let panel = stack.top_rect().unwrap();
        assert_eq!(panel.origin, Point::new(origin.0 as f32, origin.1 as f32));
        assert_eq!(panel.size, Size::new(size.0 as f32, size.1 as f32));
        let mut bytes = vec![];
        drawer
            .paint(&stack, &mut bytes, &["界👩‍💻abc", "\x1b\n\tSafe", "e\u{301}"])
            .unwrap();
        let text = String::from_utf8(bytes).unwrap();
        assert!(text.starts_with(&format!("\x1b[{};{}H", origin.1 + 1, origin.0 + 1)));
        assert!(!text.contains('\n') && !text.contains('\t'));
        assert_eq!(text.matches('H').count(), size.1);
        assert!(text.contains("e\u{301}"));
        struct Broken;
        impl std::io::Write for Broken {
            fn write(&mut self, _: &[u8]) -> std::io::Result<usize> {
                Err(std::io::ErrorKind::BrokenPipe.into())
            }
            fn flush(&mut self) -> std::io::Result<()> {
                Ok(())
            }
        }
        assert_eq!(
            drawer
                .paint(&stack, &mut Broken, &["x"])
                .unwrap_err()
                .kind(),
            std::io::ErrorKind::BrokenPipe
        );
        drawer.close(&mut stack, DialogCloseRequest::Unmount, |_| true);
        assert!(stack.is_empty());
    }
}

#[test]
fn cell_writes_stay_bounded_at_tiny_fractional_and_maximum_dimensions() {
    use unicode_width::UnicodeWidthStr;
    for dimensions in [(1, 1), (2, 3), (0, 3), (3, 0), (u16::MAX, 1), (1, u16::MAX)] {
        for side in [Side::Top, Side::Bottom, Side::Left, Side::Right] {
            for extent in [0.5, 3.5, 90_000.0] {
                let mut drawer = ConsoleDrawer::new(n(100)).side(side).extent(extent);
                let mut stack = OverlayStack::new();
                let opened = drawer.open(&mut stack, dimensions, host(), vec![], |_| true);
                let mut bytes = vec![];
                drawer
                    .paint(&stack, &mut bytes, &["界👩‍💻e\u{301}\x1b\n\tlong"])
                    .unwrap();
                if dimensions.0 == 0 || dimensions.1 == 0 {
                    assert!(opened.is_none());
                    assert!(bytes.is_empty());
                    continue;
                }
                let panel = stack.top_rect().unwrap();
                let text = String::from_utf8(bytes).unwrap();
                let mut remaining = text.as_str();
                let mut count = 0;
                while !remaining.is_empty() {
                    let (position, rest) = remaining
                        .strip_prefix("\x1b[")
                        .unwrap()
                        .split_once('H')
                        .unwrap();
                    let (row, column) = position.split_once(';').unwrap();
                    let y: u16 = row.parse().unwrap();
                    let x: u16 = column.parse().unwrap();
                    let next = rest.find('\x1b').unwrap_or(rest.len());
                    let content = &rest[..next];
                    assert!(!content.chars().any(char::is_control));
                    let width = UnicodeWidthStr::width(content);
                    assert_eq!(width, panel.size.width.floor() as usize);
                    assert!(
                        x > 0
                            && x <= dimensions.0
                            && x as usize + width <= dimensions.0 as usize + 1
                    );
                    assert!(y > 0 && y <= dimensions.1);
                    remaining = &rest[next..];
                    count += 1;
                }
                assert_eq!(
                    count,
                    if panel.size.width.floor() == 0.0 {
                        0
                    } else {
                        panel.size.height.floor() as usize
                    }
                );
                drawer.close(&mut stack, DialogCloseRequest::Unmount, |_| true);
                assert!(stack.is_empty());
            }
        }
    }
}
