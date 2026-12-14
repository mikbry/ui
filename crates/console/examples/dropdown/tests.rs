use super::*;

fn press(recipe: &mut Recipe, code: KeyCode) {
    assert!(!recipe.event(Event::Key(KeyEvent::new(code, KeyModifiers::NONE))));
}
fn ready() -> Recipe {
    let mut recipe = Recipe::new();
    recipe.resize(80, 12);
    recipe
}

#[test]
fn disabled_skip_select_once_and_restore_actual_prior_host_focus() {
    for prior in [
        Some(node(BEFORE)),
        Some(node(TRIGGER)),
        Some(node(AFTER)),
        None,
    ] {
        let mut recipe = ready();
        recipe.focus = prior;
        recipe.open();
        assert!(recipe.model.is_focused());
        assert_eq!(
            recipe.stack.top_owned(),
            &[
                node(ROOT_ROWS),
                node(ROOT_ROWS + 2),
                node(ROOT_ROWS + 3),
                node(VIEW_ROWS),
                node(VIEW_ROWS + 2),
            ]
        );
        recipe.model.select_index(1);
        assert_eq!(recipe.model.selected_index(), Some(0));
        press(&mut recipe, KeyCode::Enter);
        assert_eq!(recipe.actions, 1);
        assert_eq!(recipe.last, Some(Action::Root(0)));
        assert!(!recipe.model.is_open());
        assert!(!recipe.model.is_focused());
        assert!(recipe.stack.is_empty());
        assert_eq!(recipe.focus, prior);
        // A non-trigger background control cannot activate the closed menu.
        recipe.focus = Some(node(BEFORE));
        press(&mut recipe, KeyCode::Enter);
        assert_eq!(recipe.actions, 1);
    }
    let mut recipe = ready();
    recipe.open();
    press(&mut recipe, KeyCode::Down);
    assert_eq!(recipe.model.selected_index(), Some(2));
    press(&mut recipe, KeyCode::Up);
    assert_eq!(recipe.model.selected_index(), Some(0));
    press(&mut recipe, KeyCode::Char(' '));
    assert_eq!(recipe.last, Some(Action::Root(0)));
}

#[test]
fn trigger_guard_background_isolation_escape_and_bidirectional_tab() {
    let mut recipe = ready();
    recipe.focus = Some(node(TRIGGER));
    press(&mut recipe, KeyCode::Char('d'));
    press(&mut recipe, KeyCode::Enter);
    assert!(!recipe.model.is_open());
    press(&mut recipe, KeyCode::Char(' '));
    assert!(!recipe.model.is_open());
    // Explicit host open remains available when the trigger is disabled.
    press(&mut recipe, KeyCode::Char('o'));
    press(&mut recipe, KeyCode::Char('d'));
    assert!(recipe.disabled);
    press(&mut recipe, KeyCode::Char('q'));
    assert!(recipe.model.is_open());
    press(&mut recipe, KeyCode::Esc);
    assert_eq!(recipe.focus, Some(node(TRIGGER)));
    assert_eq!(recipe.actions, 0);
    for (code, destination) in [(KeyCode::Tab, AFTER), (KeyCode::BackTab, BEFORE)] {
        recipe.focus = Some(node(TRIGGER));
        recipe.open();
        press(&mut recipe, code);
        assert!(recipe.stack.is_empty());
        assert_eq!(recipe.focus, Some(node(destination)));
    }
    recipe.focus = Some(node(TRIGGER));
    recipe.open();
    recipe.event(Event::Key(KeyEvent::new(KeyCode::Tab, KeyModifiers::SHIFT)));
    assert_eq!(recipe.focus, Some(node(BEFORE)));
}

#[test]
fn reentrant_host_action_and_refresh_leave_one_life_then_cleanup() {
    let mut recipe = ready();
    recipe.open();
    recipe.open();
    assert_eq!(recipe.stack.len(), 1);
    press(&mut recipe, KeyCode::Down);
    press(&mut recipe, KeyCode::Enter);
    assert_eq!(recipe.actions, 1);
    assert_eq!(recipe.last, Some(Action::Root(2)));
    assert!(recipe.model.is_open());
    assert_eq!(recipe.stack.len(), 1);
    assert_eq!(recipe.stack.top().unwrap().trigger, Some(node(BEFORE)));
    assert!(recipe.pending.borrow().is_empty());
    press(&mut recipe, KeyCode::Esc);
    assert_eq!(recipe.focus, Some(node(BEFORE)));
    recipe.close();
    recipe.close();
    assert!(recipe.stack.is_empty());
    assert_eq!(recipe.actions, 1);
}

#[test]
fn release_repeat_modified_keys_and_focus_gain_never_activate() {
    let mut recipe = ready();
    recipe.focus = Some(node(TRIGGER));
    for kind in [KeyEventKind::Release, KeyEventKind::Repeat] {
        let mut event = KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE);
        event.kind = kind;
        recipe.event(Event::Key(event));
        assert!(!recipe.model.is_open());
    }
    recipe.open();
    for kind in [KeyEventKind::Release, KeyEventKind::Repeat] {
        let mut event = KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE);
        event.kind = kind;
        recipe.event(Event::Key(event));
    }
    recipe.event(Event::Key(KeyEvent::new(
        KeyCode::Enter,
        KeyModifiers::CONTROL,
    )));
    recipe.event(Event::Key(KeyEvent::new(KeyCode::Down, KeyModifiers::ALT)));
    assert_eq!(recipe.model.selected_index(), Some(0));
    assert_eq!(recipe.actions, 0);
    recipe.event(Event::FocusLost);
    assert!(!recipe.model.is_open());
    assert!(recipe.stack.is_empty());
    assert_eq!(recipe.focus, None);
    recipe.event(Event::FocusGained);
    press(&mut recipe, KeyCode::Enter);
    assert_eq!(recipe.actions, 0);
    assert_eq!(recipe.focus, None);
}

#[test]
fn resize_flips_clamps_preserves_selection_and_suspends_without_stale_regions() {
    let mut recipe = ready();
    recipe.open();
    press(&mut recipe, KeyCode::Down);
    for (columns, rows) in [(80, 12), (MIN_COLUMNS, MIN_ROWS), (50, 20)] {
        recipe.resize(columns, rows);
        let rect = recipe.stack.top_rect().unwrap();
        assert!(rect.origin.x >= 0.0 && rect.origin.y >= 0.0);
        assert!(rect.origin.x + rect.size.width <= f32::from(columns - 1));
        assert!(rect.origin.y + rect.size.height <= f32::from(recipe.trigger_row()));
        assert_eq!(recipe.model.selected_index(), Some(2));
        assert_eq!(recipe.stack.len(), 1);
        assert_eq!(recipe.stack.top().unwrap().trigger, Some(node(BEFORE)));
    }
    for (columns, rows) in [
        (MIN_COLUMNS - 1, MIN_ROWS),
        (MIN_COLUMNS, MIN_ROWS - 1),
        (0, 0),
        (1, 1),
    ] {
        recipe.event(Event::Resize(columns, rows));
        assert!(recipe.stack.is_empty());
        assert!(!recipe.model.is_open());
        press(&mut recipe, KeyCode::Char('o'));
        press(&mut recipe, KeyCode::Enter);
        assert_eq!(recipe.actions, 0);
        let mut bytes = Vec::new();
        recipe.paint(&mut bytes).unwrap();
        assert!(!String::from_utf8(bytes).unwrap().contains("Reopen"));
    }
    recipe.resize(80, 12);
    assert!(!recipe.model.is_open());
    recipe.open();
    assert_eq!(recipe.stack.top().unwrap().trigger, Some(node(BEFORE)));
    recipe.close();
}

#[test]
fn covered_overlay_does_not_navigate_confirm_or_dismiss_the_dropdown() {
    let mut recipe = ready();
    recipe.open();
    press(&mut recipe, KeyCode::Up);
    press(&mut recipe, KeyCode::Right);
    recipe.stack.push(OverlayEntry {
        node: node(99),
        rect: recipe.panel(),
        owned: vec![],
        dismiss: DismissOn::popover(),
        modal: true,
        trigger: None,
    });
    let covered = recipe.stack.top_rect();
    recipe.resize(60, 10);
    recipe.open();
    assert_eq!(recipe.stack.top_rect(), covered);
    for code in [KeyCode::Down, KeyCode::Enter, KeyCode::Esc, KeyCode::Tab] {
        press(&mut recipe, code);
    }
    assert_eq!(recipe.model.selected_index(), Some(3));
    assert_eq!(recipe.model.active_submenu(), Some(3));
    assert_eq!(recipe.focus, Some(node(VIEW_ROWS)));
    assert_eq!(recipe.actions, 0);
    assert!(recipe.model.is_open());
    let mut bytes = Vec::new();
    recipe.paint(&mut bytes).unwrap();
    let screen = String::from_utf8(bytes).unwrap();
    assert!(!screen.contains("View >") && !screen.contains("Details"));
    recipe.focus = Some(node(99));
    recipe.close();
    assert_eq!(recipe.stack.top_node(), Some(node(99)));
    assert_eq!(recipe.focus, Some(node(99)));
    assert_eq!(recipe.model.active_submenu(), None);
}

#[test]
fn independent_owners_do_not_share_callbacks_focus_or_cleanup() {
    let mut first = ready();
    let mut second = ready();
    second.focus = Some(node(AFTER));
    first.open();
    second.open();
    press(&mut first, KeyCode::Down);
    press(&mut first, KeyCode::Enter);
    assert_eq!(first.actions, 1);
    assert_eq!(second.actions, 0);
    assert_eq!(second.model.selected_index(), Some(0));
    first.close();
    drop(first);
    press(&mut second, KeyCode::Enter);
    assert_eq!(second.actions, 1);
    assert_eq!(second.focus, Some(node(AFTER)));
    assert!(second.stack.is_empty());
}

#[test]
fn emitted_cursor_moves_and_text_stay_in_bounds_even_at_tiny_sizes() {
    for (columns, rows) in [
        (0, 0),
        (1, 1),
        (10, 4),
        (MIN_COLUMNS - 1, MIN_ROWS - 1),
        (MIN_COLUMNS, MIN_ROWS),
        (80, 12),
        (u16::MAX, u16::MAX),
    ] {
        let mut recipe = ready();
        recipe.resize(columns, rows);
        recipe.open();
        press(&mut recipe, KeyCode::Up);
        press(&mut recipe, KeyCode::Right);
        let mut bytes = Vec::new();
        recipe.paint(&mut bytes).unwrap();
        let mut rest = bytes.as_slice();
        let (mut x, mut y) = (0, 0);
        while !rest.is_empty() {
            if rest.starts_with(b"\x1b[") {
                let end = rest.iter().position(u8::is_ascii_alphabetic).unwrap();
                if rest[end] == b'H' {
                    let position = std::str::from_utf8(&rest[2..end]).unwrap();
                    let (row, column) = position.split_once(';').unwrap();
                    y = row.parse::<u16>().unwrap() - 1;
                    x = column.parse::<u16>().unwrap() - 1;
                } else {
                    assert_eq!(&rest[..=end], b"\x1b[2J");
                }
                rest = &rest[end + 1..];
            } else {
                assert!(rest[0].is_ascii_graphic() || rest[0] == b' ');
                assert!(
                    x < columns.saturating_sub(1) && y < rows,
                    "text escaped {columns}x{rows} at {x},{y}"
                );
                x += 1;
                rest = &rest[1..];
            }
        }
    }
}

#[test]
fn view_navigation_returns_to_its_owner_and_routes_only_the_activated_leaf() {
    let mut recipe = ready();
    recipe.focus = Some(node(TRIGGER));
    press(&mut recipe, KeyCode::Enter);
    press(&mut recipe, KeyCode::Right); // Duplicate is a leaf.
    assert_eq!(recipe.model.active_submenu(), None);
    press(&mut recipe, KeyCode::Up); // Wrap from Duplicate to View.
    for (open, back) in [
        (KeyCode::Right, KeyCode::Left),
        (KeyCode::Enter, KeyCode::Esc),
        (KeyCode::Char(' '), KeyCode::Left),
    ] {
        press(&mut recipe, open);
        assert_eq!(recipe.model.active_submenu(), Some(3));
        assert_eq!(recipe.focus, Some(node(VIEW_ROWS)));
        assert_eq!(recipe.stack.len(), 1);
        press(&mut recipe, KeyCode::Right);
        press(&mut recipe, KeyCode::Down);
        assert_eq!(recipe.focus, Some(node(VIEW_ROWS + 2)));
        press(&mut recipe, KeyCode::Down);
        assert_eq!(recipe.focus, Some(node(VIEW_ROWS)));
        press(&mut recipe, KeyCode::Up);
        assert_eq!(recipe.focus, Some(node(VIEW_ROWS + 2)));
        press(&mut recipe, back);
        assert_eq!(recipe.focus, Some(node(ROOT_ROWS + 3)));
        assert_eq!(recipe.model.active_submenu(), None);
        assert!(recipe.model.is_open());
        assert_eq!(recipe.actions, 0);
    }

    press(&mut recipe, KeyCode::Right);
    press(&mut recipe, KeyCode::Down);
    for kind in [KeyEventKind::Repeat, KeyEventKind::Release] {
        let mut event = KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE);
        event.kind = kind;
        recipe.event(Event::Key(event));
    }
    assert_eq!(recipe.actions, 0);
    press(&mut recipe, KeyCode::Char(' '));
    assert_eq!(recipe.last, Some(Action::View(2))); // Root(2) would reopen.
    assert_eq!(recipe.actions, 1);
    assert_eq!(recipe.focus, Some(node(TRIGGER)));
    assert_eq!(recipe.model.active_submenu(), None);
    assert!(recipe.stack.is_empty());
    assert!(recipe.pending.borrow().is_empty());

    press(&mut recipe, KeyCode::Enter);
    assert_eq!(recipe.model.active_submenu(), None);
    press(&mut recipe, KeyCode::Right);
    assert_eq!(recipe.focus, Some(node(VIEW_ROWS)));
    press(&mut recipe, KeyCode::Enter);
    assert_eq!(recipe.last, Some(Action::View(0)));
    assert_eq!(recipe.actions, 2);
}

#[test]
fn nested_resize_and_dismissal_preserve_or_clear_both_levels() {
    for (dismiss, destination) in [
        (
            Event::Resize(MIN_COLUMNS - 1, MIN_ROWS),
            Some(node(TRIGGER)),
        ),
        (Event::FocusLost, None),
        (
            Event::Key(KeyEvent::new(KeyCode::Tab, KeyModifiers::NONE)),
            Some(node(AFTER)),
        ),
        (
            Event::Key(KeyEvent::new(KeyCode::BackTab, KeyModifiers::SHIFT)),
            Some(node(BEFORE)),
        ),
    ] {
        let mut recipe = ready();
        recipe.focus = Some(node(TRIGGER));
        press(&mut recipe, KeyCode::Enter);
        press(&mut recipe, KeyCode::Up);
        press(&mut recipe, KeyCode::Right);
        press(&mut recipe, KeyCode::Down);
        for (columns, rows) in [
            (MIN_COLUMNS, MIN_ROWS),
            (SIDE_BY_SIDE_COLUMNS, MIN_ROWS),
            (60, 16),
        ] {
            recipe.event(Event::Resize(columns, rows));
            recipe.open(); // Refresh keeps the selected child and return stop.
            let root = recipe.stack.top_rect().unwrap();
            let menu = recipe.model.submenu(3).unwrap();
            if columns >= SIDE_BY_SIDE_COLUMNS {
                let child = recipe.submenu_panel(root, 3, menu);
                assert!(child.origin.x >= 0.0 && child.origin.y >= 0.0);
                assert!(child.origin.x + child.size.width < root.origin.x);
                assert!(child.origin.y + child.size.height <= f32::from(rows));
            }
            assert_eq!(recipe.model.active_submenu(), Some(3));
            assert_eq!(menu.selected_index(), Some(2));
            assert_eq!(recipe.focus, Some(node(VIEW_ROWS + 2)));
            assert_eq!(recipe.stack.len(), 1);
            assert_eq!(recipe.stack.top().unwrap().trigger, Some(node(TRIGGER)));
        }
        recipe.event(dismiss);
        assert_eq!(recipe.focus, destination);
        assert!(recipe.stack.is_empty());
        assert!(!recipe.model.is_open());
        assert_eq!(recipe.model.active_submenu(), None);
        assert_eq!(recipe.actions, 0);
        assert!(recipe.pending.borrow().is_empty());
        recipe.event(Event::Resize(80, 12));
        recipe.event(Event::FocusGained);
        assert!(!recipe.model.is_open());
        let mut bytes = Vec::new();
        recipe.paint(&mut bytes).unwrap();
        let screen = String::from_utf8(bytes).unwrap();
        assert!(!screen.contains("View >") && !screen.contains("Compact"));
    }
}
