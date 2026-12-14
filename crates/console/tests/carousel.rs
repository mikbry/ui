use crossterm::event::{KeyCode, KeyEvent, KeyEventKind, KeyModifiers};
use mikui_console::terminal_text::column_width;
use mikui_console::{CarouselFocus as Focus, CarouselLine as Line, ConsoleCarousel};
use mikui_core::headless::{Carousel, CarouselOrientation};
use mikui_runtime::NodeId;
use std::{cell::RefCell, io, rc::Rc};

fn id(i: u32) -> NodeId {
    NodeId::from_raw(i, 0)
}
fn refresh(c: &mut ConsoleCarousel) {
    assert!(c.refresh(80, 12, |i| vec![
        Line::Text(format!("selected-{i}")),
        Line::Action {
            id: id(i as u32),
            label: "Use".into(),
            disabled: false
        },
    ]));
}
fn key(c: &mut ConsoleCarousel, code: KeyCode) -> mikui_console::CarouselKeyOutcome {
    c.key(KeyEvent::new(code, KeyModifiers::NONE))
}

#[test]
fn public_entry_points_project_only_selected_and_delegate_contract() {
    let calls = Rc::new(RefCell::new(Vec::new()));
    let output = calls.clone();
    let mut c = ConsoleCarousel::new(
        Carousel::builder()
            .slide_count(3)
            .on_change(move |i| output.borrow_mut().push(i))
            .build(),
    );
    refresh(&mut c);
    assert_eq!(c.focus(), None);
    assert!(!key(&mut c, KeyCode::Right).consumed);
    assert!(c.set_focus(Some(Focus::Navigation)));
    assert!(!key(&mut c, KeyCode::Enter).consumed);
    assert!(!key(&mut c, KeyCode::Down).consumed);
    assert!(key(&mut c, KeyCode::Left).consumed);
    assert!(calls.borrow().is_empty());
    key(&mut c, KeyCode::End);
    assert_eq!(*calls.borrow(), [Some(2)]);
    refresh(&mut c);
    let mut bytes = Vec::new();
    c.paint(&mut bytes).unwrap();
    let text = String::from_utf8(bytes).unwrap();
    assert!(text.contains("selected-2"));
    assert!(!text.contains("selected-0"));
    assert!(text.contains("Next (disabled)"));
    key(&mut c, KeyCode::Tab);
    key(&mut c, KeyCode::Tab);
    assert_eq!(c.focus(), Some(Focus::Next));
    for code in [KeyCode::Enter, KeyCode::Char(' ')] {
        key(&mut c, code);
    }
    assert_eq!(c.focus(), Some(Focus::Next));
    assert_eq!(*calls.borrow(), [Some(2)]);
    c.model_mut().set_disabled(true);
    refresh(&mut c);
    key(&mut c, KeyCode::BackTab);
    key(&mut c, KeyCode::Enter);
    assert_eq!(c.model().selected(), Some(2));
    assert_eq!(c.focus(), Some(Focus::Previous));
    c.set_focus(Some(Focus::Slide(id(2))));
    assert_eq!(key(&mut c, KeyCode::Enter).activate, Some(id(2)));
    c.set_focus(Some(Focus::Navigation));
    assert!(!key(&mut c, KeyCode::Home).consumed);
    c.model_mut().set_slide_count(1);
    refresh(&mut c);
    assert_eq!(c.model().selected(), Some(0));
    c.model_mut().set_disabled(false);
    assert!(key(&mut c, KeyCode::Right).consumed);
    assert_eq!(c.model().selected(), Some(0));
    c.model_mut().set_slide_count(0);
    assert!(c.refresh(80, 12, |_| panic!("empty slide callback")));
    assert!(!key(&mut c, KeyCode::End).consumed);
    assert_eq!(*calls.borrow(), [Some(2), Some(0), None]);

    // Both normal one-glob Console entry points expose this bounded adapter.
    fn prelude(_: mikui_console::prelude::ConsoleCarousel) {}
    prelude(c);
}

#[test]
fn vertical_wrap_descendants_modifiers_releases_and_host_tab() {
    let mut c = ConsoleCarousel::new(
        Carousel::builder()
            .slide_count(3)
            .looping(true)
            .orientation(CarouselOrientation::Vertical)
            .build(),
    );
    refresh(&mut c);
    c.set_focus(Some(Focus::Navigation));
    assert!(!key(&mut c, KeyCode::Right).consumed);
    key(&mut c, KeyCode::Up);
    assert_eq!(c.model().selected(), Some(2));
    key(&mut c, KeyCode::Down);
    assert_eq!(c.model().selected(), Some(0));
    for event in [
        KeyEvent::new(KeyCode::End, KeyModifiers::CONTROL),
        KeyEvent::new_with_kind(KeyCode::End, KeyModifiers::NONE, KeyEventKind::Release),
    ] {
        assert!(!c.key(event).consumed);
    }
    refresh(&mut c);
    c.set_focus(Some(Focus::Slide(id(0))));
    for code in [KeyCode::Up, KeyCode::Down, KeyCode::Home, KeyCode::End] {
        assert!(!key(&mut c, code).consumed);
    }
    assert_eq!(key(&mut c, KeyCode::Enter).activate, Some(id(0)));
    assert_eq!(key(&mut c, KeyCode::Char(' ')).activate, Some(id(0)));
    assert!(
        !c.key(KeyEvent::new_with_kind(
            KeyCode::Enter,
            KeyModifiers::NONE,
            KeyEventKind::Repeat
        ))
        .consumed
    );
    assert!(!key(&mut c, KeyCode::Tab).consumed);
    assert_eq!(c.focus(), None);
    assert!(!key(&mut c, KeyCode::Enter).consumed);
    c.set_focus(Some(Focus::Navigation));
    assert!(!key(&mut c, KeyCode::BackTab).consumed);
    assert_eq!(c.focus(), None);
}

#[test]
fn stale_rows_focus_reentry_and_small_terminals_are_inert() {
    let mut c = ConsoleCarousel::new(Carousel::builder().slide_count(3).build());
    refresh(&mut c);
    c.set_focus(Some(Focus::Slide(id(0))));
    c.model_mut().select(2);
    assert_eq!(key(&mut c, KeyCode::Enter).activate, None);
    assert_eq!(c.focus(), Some(Focus::Navigation));
    refresh(&mut c);
    assert!(!c.set_focus(Some(Focus::Slide(id(0)))));
    c.set_focus(Some(Focus::Slide(id(2))));
    c.refresh(24, 6, |_| {
        vec![
            Line::Text("a".into()),
            Line::Text("b".into()),
            Line::Action {
                id: id(2),
                label: "clipped action".into(),
                disabled: false,
            },
        ]
    });
    assert_eq!(c.focus(), Some(Focus::Navigation));
    assert!(!c.set_focus(Some(Focus::Slide(id(2)))));
    for (columns, rows) in [(0, 0), (23, 12), (80, 5)] {
        assert!(!c.refresh(columns, rows, |_| panic!("too small callback")));
        let mut bytes = Vec::new();
        c.paint(&mut bytes).unwrap();
        assert!(bytes.is_empty());
        for code in [KeyCode::Tab, KeyCode::Right, KeyCode::Enter] {
            assert!(!key(&mut c, code).consumed);
        }
        assert!(!c.set_focus(Some(Focus::Navigation)));
        refresh(&mut c);
        assert_eq!(c.focus(), None);
        c.set_focus(Some(Focus::Next));
        key(&mut c, KeyCode::Enter);
        assert_eq!(c.focus(), Some(Focus::Next));
    }
    c.suspend();
    c.suspend();
    refresh(&mut c);
    assert_eq!(c.focus(), None);
}

#[test]
fn refresh_preserves_action_identity_and_reentry_runs_after_input_returns() {
    let mut c = ConsoleCarousel::new(Carousel::builder().slide_count(2).build());
    refresh(&mut c);
    c.set_focus(Some(Focus::Slide(id(0))));
    c.refresh(80, 12, |_| {
        vec![
            Line::Action {
                id: id(9),
                label: "inserted".into(),
                disabled: false,
            },
            Line::Action {
                id: id(0),
                label: "same identity".into(),
                disabled: false,
            },
        ]
    });
    assert_eq!(c.focus(), Some(Focus::Slide(id(0))));
    let result = key(&mut c, KeyCode::Enter);
    assert_eq!(result.activate, Some(id(0)));
    // The host can unmount and immediately rebuild in response to this action.
    c.suspend();
    c.model_mut().select(1);
    refresh(&mut c);
    assert_eq!(c.focus(), None);
    assert!(!key(&mut c, KeyCode::Enter).consumed);
    c.set_focus(Some(Focus::Slide(id(1))));
    c.refresh(80, 12, |_| {
        vec![Line::Action {
            id: NodeId::from_raw(1, 1),
            label: "replacement generation".into(),
            disabled: false,
        }]
    });
    assert_eq!(c.focus(), Some(Focus::Navigation));
    assert_eq!(key(&mut c, KeyCode::Enter).activate, None);
    assert!(
        !c.key(KeyEvent::new(KeyCode::Tab, KeyModifiers::SHIFT))
            .consumed
    );
    assert_eq!(c.focus(), None);
}

#[test]
fn paint_clips_cells_filters_escapes_and_propagates_write_failure() {
    let mut c = ConsoleCarousel::new(Carousel::builder().slide_count(1).build());
    c.refresh(24, 6, |_| {
        vec![
            Line::Text("界e\u{301}".repeat(30)),
            Line::Action {
                id: id(0),
                label: "unsafe\x1b[31m\n\r\t".into(),
                disabled: true,
            },
        ]
    });
    c.set_focus(Some(Focus::Slide(id(0))));
    assert_eq!(key(&mut c, KeyCode::Enter).activate, None);
    let mut bytes = Vec::new();
    c.paint(&mut bytes).unwrap();
    let text = String::from_utf8(bytes).unwrap();
    assert!(!text.contains("\x1b[31m"));
    assert!(!text.contains('\n'));
    assert!(text.contains("界e\u{301}"));
    for row in text.split('\x1b').skip(1) {
        let (_, content) = row.split_once('H').unwrap();
        assert_eq!(column_width(content), 23);
    }
    struct Broken;
    impl io::Write for Broken {
        fn write(&mut self, _: &[u8]) -> io::Result<usize> {
            Err(io::ErrorKind::BrokenPipe.into())
        }
        fn flush(&mut self) -> io::Result<()> {
            Ok(())
        }
    }
    assert_eq!(
        c.paint(&mut Broken).unwrap_err().kind(),
        io::ErrorKind::BrokenPipe
    );
    c.suspend();
    c.paint(&mut Broken).unwrap();
}
