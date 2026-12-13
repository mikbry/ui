use crossterm::event::{KeyCode, KeyEvent, KeyEventKind, KeyModifiers};
use mikui_console::generic_dialog::{ConsoleDialogCloseRequest as Request, ConsoleDialogLayer};
use mikui_core::{
    geometry::{Point, Rect, Size},
    headless::{DialogCloseReason as Reason, DialogOpenReason as Open},
    overlay::{DismissOn, OverlayEntry},
};
use mikui_runtime::NodeId;

fn n(i: u32) -> NodeId {
    NodeId::from_raw(i, 0)
}
fn press(code: KeyCode) -> KeyEvent {
    KeyEvent::new(code, KeyModifiers::NONE)
}
fn layer() -> ConsoleDialogLayer {
    let mut layer = ConsoleDialogLayer::new();
    assert!(layer.mount(n(10)));
    assert!(layer.mount(n(20)));
    layer
}
fn open(layer: &mut ConsoleDialogLayer) {
    layer
        .open(
            n(10),
            Open::Trigger(n(9)),
            (80, 24),
            vec![n(1), n(2), n(3)],
            |_| true,
        )
        .unwrap();
}
fn foreign(layer: &mut ConsoleDialogLayer) {
    layer.stack_mut().push(OverlayEntry {
        node: n(30),
        rect: Rect::new(Point::ZERO, Size::new(10.0, 5.0)),
        owned: vec![n(31)],
        trigger: Some(n(1)),
        modal: true,
        dismiss: DismissOn::modal(),
    });
}

#[test]
fn wrap_refresh_and_ordinary_activation_do_not_confirm() {
    let mut l = layer();
    open(&mut l);
    l.key(press(KeyCode::BackTab), false, |_| true);
    assert_eq!(l.focus(), Some(n(3)));
    l.key(press(KeyCode::Tab), false, |_| true);
    assert_eq!(l.focus(), Some(n(1)));
    assert_eq!(
        l.key(press(KeyCode::Enter), false, |_| true)
            .activate
            .unwrap()
            .1,
        n(1)
    );
    assert!(l.is_open(n(10)));
    l.refresh(n(10), (40, 12), vec![n(1), n(2), n(3)], |id| id != n(1));
    assert_eq!(l.focus(), Some(n(2)));
    l.key(press(KeyCode::BackTab), false, |id| id != n(1));
    assert_eq!(l.focus(), Some(n(3)));
}

#[test]
fn repeated_open_preserves_actual_opener_cursor_and_life() {
    let mut l = layer();
    open(&mut l);
    let life = l.generation(n(10)).unwrap();
    l.key(press(KeyCode::Tab), false, |_| true);
    assert!(l
        .open(n(10), Open::Trigger(n(8)), (20, 10), vec![n(4)], |_| true)
        .is_none());
    assert_eq!(l.focus(), Some(n(2)));
    assert_eq!(l.stack().len(), 1);
    let closed = l
        .request_close(&life, Request::Programmatic, |_| true)
        .unwrap();
    assert_eq!(closed.refocus, Some(n(9)));
}

#[test]
fn initially_ineligible_programmatic_capture_cannot_be_resurrected_by_refresh() {
    let mut l = layer();
    let opened = l
        .open(
            n(10),
            Open::Programmatic {
                return_focus: Some(n(9)),
            },
            (80, 24),
            vec![n(1)],
            |id| id != n(9),
        )
        .unwrap();
    assert_eq!(opened.reason, Open::Programmatic { return_focus: None });
    l.refresh(n(10), (80, 24), vec![n(1)], |_| true);
    assert_eq!(
        l.key(press(KeyCode::Esc), false, |_| true)
            .closed
            .unwrap()
            .refocus,
        None
    );
}

#[test]
fn typed_control_reasons_validation_and_exactly_once() {
    for (request, reason) in [
        (Request::CloseControl(n(2)), Reason::CloseControl(n(2))),
        (Request::Cancel(n(2)), Reason::Cancel(n(2))),
        (Request::Confirm(n(2)), Reason::Confirm(n(2))),
        (Request::Programmatic, Reason::Programmatic),
    ] {
        let mut l = layer();
        open(&mut l);
        let life = l.generation(n(10)).unwrap();
        assert!(l
            .request_close(&life, Request::Confirm(n(99)), |_| true)
            .is_none());
        assert!(l
            .request_close(&life, Request::Confirm(n(2)), |id| id != n(2))
            .is_none());
        let c = l.request_close(&life, request, |_| true).unwrap();
        assert_eq!((c.reason, c.refocus), (reason, Some(n(9))));
        assert!(l.request_close(&life, request, |_| true).is_none());
        assert!(!l.is_open(n(10)));
        assert!(l.stack().is_empty());
        assert_eq!(l.focus(), None);
    }
}

#[test]
fn nested_topmost_and_return_to_actual_parent_control() {
    let mut l = layer();
    open(&mut l);
    let parent = l.generation(n(10)).unwrap();
    assert!(l
        .open(n(20), Open::Trigger(n(9)), (80, 24), vec![n(21)], |_| true)
        .is_none());
    l.open(
        n(20),
        Open::Trigger(n(2)),
        (80, 24),
        vec![n(21), n(22)],
        |_| true,
    )
    .unwrap();
    assert!(l
        .request_close(&parent, Request::Cancel(n(1)), |_| true)
        .is_none());
    l.key(press(KeyCode::BackTab), false, |_| true);
    assert_eq!(l.focus(), Some(n(22)));
    let result = l.key(press(KeyCode::Esc), false, |_| true);
    assert_eq!(result.target, Some(n(20)));
    assert_eq!(result.closed.unwrap().refocus, Some(n(2)));
    assert!(l.is_open(n(10)));
    assert_eq!(l.focus(), Some(n(2)));
}

#[test]
fn foreign_top_never_routes_or_paints_lower_and_covered_unmount_preserves_it() {
    let mut l = layer();
    open(&mut l);
    foreign(&mut l);
    let life = l.generation(n(10)).unwrap();
    let outcome = l.key(press(KeyCode::Esc), false, |_| true);
    assert_eq!(outcome.target, Some(n(30)));
    assert!(!outcome.consumed);
    assert!(outcome.closed.is_none());
    assert!(l
        .request_close(&life, Request::Confirm(n(1)), |_| true)
        .is_none());
    let mut paint = vec![];
    l.paint(&mut paint, &["must not paint"]).unwrap();
    assert!(paint.is_empty());
    assert_eq!(l.focus(), None);
    let c = l.unmount(n(10), |_| true).unwrap();
    assert_eq!((c.reason, c.refocus), (Reason::Unmount, None));
    assert_eq!(l.stack().top_node(), Some(n(30)));
    assert_eq!(l.stack().top().unwrap().trigger, None);
}

#[test]
fn live_return_eligibility_generation_absence_and_parent_invalidation() {
    for opener in [None, Some(n(9)), Some(NodeId::from_raw(9, 1))] {
        let mut l = layer();
        l.open(
            n(10),
            Open::Programmatic {
                return_focus: opener,
            },
            (80, 24),
            vec![],
            |_| true,
        )
        .unwrap();
        let c = l
            .key(press(KeyCode::Esc), false, |id| id != n(9))
            .closed
            .unwrap();
        assert_eq!(c.refocus, opener.filter(|id| *id != n(9)));
    }
    let mut l = layer();
    open(&mut l);
    l.open(n(20), Open::Trigger(n(1)), (80, 24), vec![n(21)], |_| true)
        .unwrap();
    l.refresh(n(10), (80, 24), vec![n(2)], |_| true);
    l.refresh(n(20), (80, 24), vec![n(21)], |_| true);
    assert_eq!(
        l.key(press(KeyCode::Esc), false, |_| true)
            .closed
            .unwrap()
            .refocus,
        None
    );
    assert_eq!(l.focus(), Some(n(2)));
}

#[test]
fn reentry_stale_duplicate_cross_owner_and_remount_tokens_are_rejected() {
    let mut l = layer();
    open(&mut l);
    let old = l.generation(n(10)).unwrap();
    l.key(press(KeyCode::Esc), false, |_| true).closed.unwrap();
    // Application callback executes here, after the transition and owner borrow.
    open(&mut l);
    assert!(l
        .request_close(&old, Request::Confirm(n(1)), |_| true)
        .is_none());
    let current = l.generation(n(10)).unwrap();
    let mut other = layer();
    open(&mut other);
    assert!(other
        .request_close(&current, Request::Programmatic, |_| true)
        .is_none());
    l.unmount(n(10), |_| true).unwrap();
    l.mount(n(10));
    open(&mut l);
    assert!(l
        .request_close(&current, Request::Programmatic, |_| true)
        .is_none());
    assert!(l.is_open(n(10)));
}

#[test]
fn modifiers_descendant_consumption_and_key_tails_cannot_close_a_new_life() {
    let mut l = layer();
    open(&mut l);
    for code in [KeyCode::Esc, KeyCode::Enter, KeyCode::Tab] {
        let r = l.key(KeyEvent::new(code, KeyModifiers::CONTROL), false, |_| true);
        assert!(r.consumed && r.closed.is_none() && r.activate.is_none());
        let r = l.key(press(code), true, |_| true);
        assert!(r.consumed && r.closed.is_none() && r.activate.is_none());
    }
    l.key(press(KeyCode::Esc), false, |_| true).closed.unwrap();
    let mut repeat = press(KeyCode::Esc);
    repeat.kind = KeyEventKind::Repeat;
    assert!(l.key(repeat, false, |_| true).consumed); // no leak to background
    open(&mut l);
    assert!(l.key(repeat, false, |_| true).closed.is_none());
    repeat.kind = KeyEventKind::Release;
    assert!(l.key(repeat, false, |_| true).closed.is_none());
    assert!(l.is_open(n(10)));
    assert!(l.key(press(KeyCode::Esc), false, |_| true).closed.is_some());
}

#[test]
fn empty_panel_fallback_and_invalid_viewport_require_explicit_close() {
    let mut l = layer();
    assert!(l
        .open(n(10), Open::Trigger(n(9)), (80, 24), vec![n(1)], |_| false)
        .is_none());
    for size in [(0, 0), (1, 24), (80, 0)] {
        assert!(l
            .open(
                n(10),
                Open::Programmatic { return_focus: None },
                size,
                vec![],
                |_| true
            )
            .is_none());
    }
    l.open(
        n(10),
        Open::Programmatic { return_focus: None },
        (80, 24),
        vec![n(10)],
        |_| true,
    )
    .unwrap();
    assert_eq!(l.focus(), Some(n(10)));
    assert!(l
        .key(press(KeyCode::Enter), false, |_| true)
        .activate
        .is_none());
    l.refresh(n(10), (0, 0), vec![], |_| true);
    let mut bytes = vec![];
    l.paint(&mut bytes, &["hidden"]).unwrap();
    assert!(bytes.is_empty());
    assert!(l.is_open(n(10)));
    assert_eq!(
        l.key(press(KeyCode::Esc), false, |_| true)
            .closed
            .unwrap()
            .reason,
        Reason::Escape
    );
    l.refresh(n(10), (80, 24), vec![], |_| true);
    assert!(!l.is_open(n(10)));
}

#[test]
fn shutdown_removes_only_owned_entries_once_and_expires_tokens() {
    let mut l = layer();
    open(&mut l);
    l.open(n(20), Open::Trigger(n(2)), (80, 24), vec![n(21)], |_| true)
        .unwrap();
    let old = l.generation(n(20)).unwrap();
    foreign(&mut l);
    let events = l.shutdown(|_| true);
    assert_eq!(
        events
            .iter()
            .map(|(n, c)| (*n, c.reason, c.refocus))
            .collect::<Vec<_>>(),
        vec![
            (n(20), Reason::Unmount, None),
            (n(10), Reason::Unmount, None)
        ]
    );
    assert_eq!(l.stack().len(), 1);
    assert_eq!(l.stack().top_node(), Some(n(30)));
    assert!(l.shutdown(|_| true).is_empty());
    l.mount(n(20));
    l.open(
        n(20),
        Open::Programmatic { return_focus: None },
        (80, 24),
        vec![],
        |_| true,
    )
    .unwrap();
    assert!(l
        .request_close(&old, Request::Programmatic, |_| true)
        .is_none());
}

#[test]
fn shutdown_never_returns_an_intermediate_parent_focus_destination() {
    let mut l = layer();
    open(&mut l);
    l.open(n(20), Open::Trigger(n(2)), (80, 24), vec![n(21)], |_| true)
        .unwrap();
    let events = l.shutdown(|_| true);
    assert_eq!(
        events
            .iter()
            .map(|(n, c)| (*n, c.refocus))
            .collect::<Vec<_>>(),
        vec![(n(20), None), (n(10), Some(n(9)))]
    );
    assert!(l.stack().is_empty());
}

#[test]
fn paint_clips_cells_filters_control_text_and_clears_after_close() {
    let mut l = layer();
    open(&mut l);
    l.refresh(n(10), (6, 2), vec![], |_| true);
    let mut bytes = vec![];
    l.paint(&mut bytes, &["a界e\u{301}Zlong", "\x1b\n\t👩‍💻x"])
        .unwrap();
    let text = String::from_utf8(bytes).unwrap();
    assert_eq!(text, "\x1b[1;1Ha界e\u{301}Z\x1b[2;1H👩‍💻x  ");
    l.unmount(n(10), |_| true);
    let mut bytes = vec![];
    l.paint(&mut bytes, &["gone"]).unwrap();
    assert!(bytes.is_empty());
}

#[test]
fn cell_bounds_stay_inside_tiny_and_maximum_terminal_dimensions() {
    use unicode_width::UnicodeWidthStr;
    for viewport in [
        (0, 0),
        (1, 1),
        (2, 1),
        (6, 2),
        (80, 24),
        (u16::MAX, u16::MAX),
    ] {
        let mut l = layer();
        open(&mut l);
        l.refresh(n(10), viewport, vec![], |_| true);
        let mut bytes = vec![];
        l.paint(&mut bytes, &["界👩‍💻e\u{301}long\x1b\n\t"; 10])
            .unwrap();
        let text = String::from_utf8(bytes).unwrap();
        let mut lines = 0;
        for line in text.split("\x1b[").skip(1) {
            let (position, content) = line.split_once('H').unwrap();
            let (row, column) = position.split_once(';').unwrap();
            let row: usize = row.parse().unwrap();
            let column: usize = column.parse().unwrap();
            assert!(row >= 1 && row <= usize::from(viewport.1));
            assert!(column >= 1);
            assert!(column - 1 + UnicodeWidthStr::width(content) < usize::from(viewport.0));
            lines += 1;
        }
        assert_eq!(
            lines,
            if viewport.0 <= 1 || viewport.1 == 0 {
                0
            } else {
                viewport.1.min(8) as usize
            }
        );
    }
}
