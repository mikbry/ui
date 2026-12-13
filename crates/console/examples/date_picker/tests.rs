use super::*;

fn date(month: u8, day: u8) -> CalendarDate {
    CalendarDate::new(2024, month, day).unwrap()
}
fn ready() -> Recipe {
    let mut recipe = Recipe::new();
    recipe.resize(80, 24);
    recipe
}
fn press(r: &mut Recipe, code: KeyCode) {
    assert!(!r.event(Event::Key(KeyEvent::new(code, KeyModifiers::NONE))));
}

#[test]
fn every_opener_obeys_disabled_focus_and_size_guards() {
    for code in [
        KeyCode::Enter,
        KeyCode::Char(' '),
        KeyCode::Down,
        KeyCode::Char('o'),
    ] {
        let mut r = ready();
        press(&mut r, code);
        assert_eq!(r.picker.is_open(), code == KeyCode::Char('o'));
        r.close();
        r.focus = Some(node(TRIGGER));
        press(&mut r, KeyCode::Char('d'));
        press(&mut r, code);
        assert!(!r.picker.is_open());
        assert!(r.stack.is_empty());
        press(&mut r, KeyCode::Char('d'));
        press(&mut r, code);
        assert!(r.picker.is_open());
        assert!(r.calendar.is_focused());
        assert_eq!(r.focus, Some(node(DAY)));
        press(&mut r, KeyCode::Char('d'));
        assert!(!r.picker.is_open());
        assert!(!r.calendar.is_focused());
        assert!(r.stack.is_empty());
        assert_eq!(r.focus, Some(node(TRIGGER)));
        press(&mut r, KeyCode::Char('d'));
        r.resize(42, 16);
        press(&mut r, code);
        assert!(!r.picker.is_open());
        assert_eq!(r.changes, 0);
    }
}

#[test]
fn bounded_keyboard_navigation_uses_calendar_and_never_selects() {
    let mut r = ready();
    r.open();
    for (code, expected) in [
        (KeyCode::Right, date(2, 1)),
        (KeyCode::Left, date(1, 31)),
        (KeyCode::PageDown, date(2, 29)),
        (KeyCode::PageDown, date(3, 3)),
        (KeyCode::Right, date(3, 3)),
        (KeyCode::Down, date(3, 3)),
        (KeyCode::PageDown, date(3, 3)),
        (KeyCode::Home, date(2, 26)),
        (KeyCode::End, date(3, 3)),
        (KeyCode::PageUp, date(2, 3)),
        (KeyCode::PageUp, date(1, 15)),
        (KeyCode::Left, date(1, 15)),
        (KeyCode::Up, date(1, 15)),
        (KeyCode::Home, date(1, 15)),
        (KeyCode::PageUp, date(1, 15)),
    ] {
        press(&mut r, code);
        assert_eq!(r.calendar.state().active, expected, "{code:?}");
        assert_eq!(r.calendar.state().month, expected.month_start());
        assert_eq!(r.calendar.selected(), None);
        assert_eq!(r.changes, 0);
    }
    assert!(!r.picker.select(&mut r.calendar, date(1, 14)));
    assert!(!r.picker.select(&mut r.calendar, date(3, 4)));
    assert!(r.picker.is_open());
    press(&mut r, KeyCode::Enter);
    assert_eq!(r.calendar.selected(), Some(date(1, 15)));
    assert_eq!(r.changes, 1);
}

#[test]
fn selection_same_selection_dismiss_and_reopen_restore_actual_prior_focus() {
    for prior in [
        Some(node(BEFORE)),
        Some(node(TRIGGER)),
        Some(node(AFTER)),
        None,
    ] {
        let mut r = ready();
        r.focus = prior;
        r.open();
        press(&mut r, KeyCode::Right);
        r.open(); // Already-open preserves navigation, one entry and return.
        assert_eq!(r.calendar.state().active, date(2, 1));
        assert_eq!(r.stack.len(), 1);
        assert_eq!(r.stack.top().unwrap().trigger, prior);
        press(&mut r, KeyCode::Enter);
        assert_eq!(r.calendar.selected(), Some(date(2, 1)));
        assert_eq!(r.changes, 1);
        assert_eq!(r.focus, prior);
        assert!(r.stack.is_empty());
        assert!(!r.calendar.is_focused());
        r.open();
        press(&mut r, KeyCode::Right);
        press(&mut r, KeyCode::Esc);
        assert_eq!(r.calendar.selected(), Some(date(2, 1)));
        r.open();
        assert_eq!(r.calendar.state().active, date(2, 1));
        press(&mut r, KeyCode::Char(' '));
        assert!(!r.picker.is_open());
        assert_eq!(r.changes, 1); // Same date dismisses without another callback.
        assert_eq!(r.focus, prior);
        r.close();
        r.close();
        assert_eq!(r.focus, prior);
    }
}

#[test]
fn enabled_stops_clear_and_bidirectional_boundary_exit() {
    let mut r = ready();
    r.focus = Some(node(TRIGGER));
    r.open();
    assert_eq!(r.stops(), [node(DAY), node(NEXT), node(CLEAR)]);
    press(&mut r, KeyCode::BackTab);
    assert_eq!(r.focus, Some(node(BEFORE)));
    assert!(!r.picker.is_open());
    r.focus = Some(node(TRIGGER));
    r.open();
    r.event(Event::Key(KeyEvent::new(KeyCode::Tab, KeyModifiers::SHIFT)));
    assert_eq!(r.focus, Some(node(BEFORE)));
    assert!(!r.picker.is_open());
    r.focus = Some(node(TRIGGER));
    r.open();
    for expected in [NEXT, CLEAR, AFTER] {
        press(&mut r, KeyCode::Tab);
        assert_eq!(r.focus, Some(node(expected)));
    }
    assert!(!r.picker.is_open());
    r.open();
    press(&mut r, KeyCode::PageDown);
    assert_eq!(
        r.stops(),
        [node(PREVIOUS), node(DAY), node(NEXT), node(CLEAR)]
    );
    press(&mut r, KeyCode::BackTab);
    assert_eq!(r.focus, Some(node(PREVIOUS)));
    press(&mut r, KeyCode::Enter);
    // Previous just became disabled; repair to the day stop.
    assert_eq!(r.focus, Some(node(DAY)));
    press(&mut r, KeyCode::PageDown);
    press(&mut r, KeyCode::PageDown);
    assert_eq!(r.stops(), [node(PREVIOUS), node(DAY), node(CLEAR)]);
    press(&mut r, KeyCode::Enter);
    r.open();
    press(&mut r, KeyCode::Tab);
    assert_eq!(r.focus, Some(node(CLEAR)));
    press(&mut r, KeyCode::Char(' '));
    assert_eq!(r.calendar.selected(), None);
    assert_eq!(r.changes, 2);
    assert!(!r.picker.is_open());
    r.open(); // Empty value preserves the last active date.
    assert_eq!(r.calendar.state().active, date(3, 3));
    press(&mut r, KeyCode::Tab);
    press(&mut r, KeyCode::Enter);
    assert_eq!(r.changes, 2); // Already empty still dismisses.
    assert!(!r.picker.is_open());
}

#[test]
fn deferred_callback_reentry_then_outside_focus_loss_and_explicit_reentry() {
    let mut r = ready();
    press(&mut r, KeyCode::Char('r'));
    r.open();
    press(&mut r, KeyCode::Enter);
    assert_eq!(r.changes, 1);
    assert!(r.picker.is_open());
    assert_eq!(r.stack.len(), 1);
    assert_eq!(r.stack.top().unwrap().trigger, Some(node(BEFORE)));
    assert!(r.pending.borrow().is_empty());
    press(&mut r, KeyCode::Enter); // Same selection: no callback to reopen.
    assert!(!r.picker.is_open());
    r.open();
    r.event(Event::FocusLost);
    assert!(!r.picker.is_open());
    assert!(r.stack.is_empty());
    assert_eq!(r.focus, None);
    r.event(Event::FocusGained);
    press(&mut r, KeyCode::Enter);
    assert!(!r.picker.is_open());
    r.open();
    press(&mut r, KeyCode::Esc);
    assert_eq!(r.focus, None);
    assert_eq!(r.changes, 1);
}

#[test]
fn nonpress_modified_and_covered_input_cannot_activate() {
    let mut r = ready();
    r.focus = Some(node(TRIGGER));
    for open in [false, true] {
        if open {
            r.open();
        }
        for code in [
            KeyCode::Enter,
            KeyCode::Char(' '),
            KeyCode::Down,
            KeyCode::Char('o'),
            KeyCode::Esc,
            KeyCode::Tab,
        ] {
            for kind in [KeyEventKind::Repeat, KeyEventKind::Release] {
                r.event(Event::Key(KeyEvent::new_with_kind(
                    code,
                    KeyModifiers::NONE,
                    kind,
                )));
            }
            for modifier in [
                KeyModifiers::CONTROL,
                KeyModifiers::ALT,
                KeyModifiers::SUPER,
            ] {
                r.event(Event::Key(KeyEvent::new(code, modifier)));
            }
        }
        assert_eq!(r.picker.is_open(), open);
        assert_eq!(r.changes, 0);
        assert_eq!(r.calendar.state().active, date(1, 31));
    }
    let mut entry = r.picker.entry(node(99), None, r.panel(), vec![]);
    entry.modal = true;
    r.stack.push(entry);
    r.focus = Some(node(99));
    for code in [
        KeyCode::Enter,
        KeyCode::Right,
        KeyCode::Esc,
        KeyCode::Tab,
        KeyCode::Char('o'),
        KeyCode::Char('d'),
    ] {
        press(&mut r, code);
    }
    let rect = r.stack.top_rect();
    r.resize(60, 20);
    assert_eq!(r.stack.top_rect(), rect);
    let mut bytes = Vec::new();
    r.paint(&mut bytes).unwrap();
    assert!(!String::from_utf8(bytes).unwrap().contains("Active:"));
    r.close();
    assert_eq!(r.stack.top_node(), Some(node(99)));
    assert_eq!(r.focus, Some(node(99)));
    assert_eq!(r.changes, 0);
}

#[test]
fn resize_suspends_without_reopening_or_losing_value_and_owners_are_independent() {
    let mut r = ready();
    let mut other = ready();
    r.open();
    press(&mut r, KeyCode::Enter);
    for (w, h) in [(80, 24), (43, 16), (60, 20)] {
        r.open();
        r.resize(w, h);
        let rect = r.stack.top_rect().unwrap();
        assert!(rect.origin.x >= 0.0 && rect.origin.y >= 4.0);
        assert!(rect.origin.x + rect.size.width <= f32::from(w - 1));
        assert!(rect.origin.y + rect.size.height <= f32::from(h - 1));
        assert_eq!(r.stack.len(), 1);
    }
    for (w, h) in [(42, 16), (43, 15), (0, 0), (1, 1)] {
        r.resize(w, h);
        press(&mut r, KeyCode::Char('o'));
        press(&mut r, KeyCode::Enter);
        assert!(!r.picker.is_open());
        assert!(!r.calendar.is_focused());
        assert!(r.stack.is_empty());
        assert_eq!(r.calendar.selected(), Some(date(1, 31)));
        assert_eq!(r.changes, 1);
    }
    r.resize(80, 24);
    assert!(!r.picker.is_open());
    other.open();
    drop(r);
    press(&mut other, KeyCode::Right);
    press(&mut other, KeyCode::Enter);
    assert_eq!(other.calendar.selected(), Some(date(2, 1)));
    assert_eq!(other.changes, 1);
}

#[test]
fn structural_range_repair_while_disabled_uses_calendar_policy() {
    let mut r = ready();
    r.open();
    press(&mut r, KeyCode::Enter);
    press(&mut r, KeyCode::Char('d'));
    r.calendar
        .set_range(CalendarRange::new(date(2, 10), date(2, 12)).unwrap());
    r.event(Event::Resize(80, 24));
    assert_eq!(r.calendar.selected(), None);
    assert_eq!(r.calendar.state().active, date(2, 10));
    assert_eq!(r.changes, 2);
    press(&mut r, KeyCode::Char('o'));
    assert!(!r.picker.is_open());
    press(&mut r, KeyCode::Char('d'));
    r.open();
    press(&mut r, KeyCode::Left);
    assert_eq!(r.calendar.state().active, date(2, 10));
    press(&mut r, KeyCode::Down);
    assert_eq!(r.calendar.state().active, date(2, 12));
}

#[test]
fn paint_is_pure_and_only_live_local_focus_shows_a_cursor() {
    let mut r = ready();
    for (event, visible) in [
        (None, false),
        (
            Some(Event::Key(KeyEvent::new(KeyCode::Tab, KeyModifiers::NONE))),
            true,
        ),
        (
            Some(Event::Key(KeyEvent::new(
                KeyCode::Enter,
                KeyModifiers::NONE,
            ))),
            true,
        ),
        (Some(Event::FocusLost), false),
        (Some(Event::FocusGained), false),
        (Some(Event::Resize(1, 1)), false),
        (Some(Event::Resize(80, 24)), false),
    ] {
        if let Some(event) = event {
            r.event(event);
        }
        let before = (
            *r.calendar.state(),
            r.focus,
            r.changes,
            r.picker.is_open(),
            r.stack.len(),
        );
        let mut first = Vec::new();
        let mut second = Vec::new();
        r.paint(&mut first).unwrap();
        r.paint(&mut second).unwrap();
        assert_eq!(first, second);
        assert_eq!(first.windows(6).any(|s| s == b"\x1b[?25h"), visible);
        assert_eq!(
            before,
            (
                *r.calendar.state(),
                r.focus,
                r.changes,
                r.picker.is_open(),
                r.stack.len()
            )
        );
        assert!(r.pending.borrow().is_empty());
    }
}

#[test]
fn every_painted_cell_and_cursor_is_bounded_at_zero_tiny_minimum_and_maximum_sizes() {
    for (columns, rows) in [
        (0, 0),
        (1, 1),
        (10, 4),
        (42, 15),
        (43, 16),
        (80, 24),
        (u16::MAX, u16::MAX),
    ] {
        let mut r = ready();
        r.resize(columns, rows);
        r.open();
        for focus in [DAY, PREVIOUS, NEXT, CLEAR, TRIGGER] {
            if r.available() {
                r.set_focus(Some(node(focus)));
            }
            let mut bytes = Vec::new();
            r.paint(&mut bytes).unwrap();
            let mut rest = bytes.as_slice();
            let (mut x, mut y) = (0u16, 0u16);
            while !rest.is_empty() {
                if rest.starts_with(b"\x1b[") {
                    let end = rest.iter().position(u8::is_ascii_alphabetic).unwrap();
                    if rest[end] == b'H' {
                        let position = std::str::from_utf8(&rest[2..end]).unwrap();
                        let (row, column) = position.split_once(';').unwrap();
                        y = row.parse::<u16>().unwrap() - 1;
                        x = column.parse::<u16>().unwrap() - 1;
                        assert!(x < columns.saturating_sub(1) && y < rows);
                    } else {
                        assert!([b"\x1b[2J".as_slice(), b"\x1b[?25h", b"\x1b[?25l"]
                            .contains(&&rest[..=end]));
                    }
                    rest = &rest[end + 1..];
                } else {
                    assert!(rest[0].is_ascii_graphic() || rest[0] == b' ');
                    assert!(
                        x < columns.saturating_sub(1) && y < rows,
                        "escaped {columns}x{rows} at {x},{y}"
                    );
                    x += 1;
                    rest = &rest[1..];
                }
            }
        }
    }
}
