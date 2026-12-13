use super::recipe::{n, Recipe};
use crossterm::event::{Event, KeyCode, KeyEvent, KeyEventKind, KeyModifiers};
use mikui_core::{
    headless::{DialogCloseRequest, DialogOpenReason},
    overlay::Side,
};

fn press(r: &mut Recipe, code: KeyCode) {
    assert!(!r.event(Event::Key(KeyEvent::new(code, KeyModifiers::NONE))));
}
fn ready() -> Recipe {
    let mut r = Recipe::new(Side::Bottom);
    r.resize(80, 24);
    r
}

#[test]
fn activation_explicit_close_and_reentry_are_separate_committed_transitions() {
    let mut r = ready();
    r.reenter = true;
    press(&mut r, KeyCode::Enter);
    assert_eq!(r.drawer.focus(), Some(n(1)));
    press(&mut r, KeyCode::Tab);
    press(&mut r, KeyCode::Char(' '));
    assert_eq!((r.saves, r.confirms, r.closes), (1, 0, 0));
    assert!(r.drawer.is_open());
    press(&mut r, KeyCode::Tab);
    press(&mut r, KeyCode::Enter);
    assert_eq!((r.confirms, r.closes), (1, 1));
    assert!(r.drawer.is_open());
    assert_eq!(r.stack.len(), 1);
    assert_eq!(r.drawer.focus(), Some(n(1)));
    // Explicit repeat/release cannot touch the replacement life.
    for kind in [KeyEventKind::Repeat, KeyEventKind::Release] {
        r.event(Event::Key(KeyEvent::new_with_kind(
            KeyCode::Enter,
            KeyModifiers::NONE,
            kind,
        )));
    }
    assert_eq!(r.closes, 1);
    press(&mut r, KeyCode::Esc);
    assert_eq!(r.focus, Some(n(9)));
    assert_eq!((r.confirms, r.closes), (1, 2));
    assert!(r.stack.is_empty());
}

#[test]
fn disabled_absent_trigger_empty_fallback_and_resize_unmount() {
    let mut r = ready();
    press(&mut r, KeyCode::Char('d'));
    press(&mut r, KeyCode::Enter);
    assert!(!r.drawer.is_open());
    press(&mut r, KeyCode::Char('e'));
    press(&mut r, KeyCode::Char('o'));
    assert_eq!(r.drawer.focus(), Some(n(100)));
    press(&mut r, KeyCode::Enter);
    press(&mut r, KeyCode::Char(' '));
    assert_eq!((r.saves, r.confirms), (0, 0));
    press(&mut r, KeyCode::Esc);
    assert_eq!(r.focus, None);
    r.open(DialogOpenReason::Programmatic { return_focus: None });
    r.resize(1, 1);
    assert!(r.stack.is_empty());
    assert!(!r.drawer.is_open());
    press(&mut r, KeyCode::Tab);
    press(&mut r, KeyCode::Enter);
    assert_eq!(r.focus, None);
    r.resize(80, 24);
    press(&mut r, KeyCode::Enter);
    assert!(!r.drawer.is_open());
    press(&mut r, KeyCode::Char('p'));
    assert!(r.drawer.is_open());
    assert!(r.close(DialogCloseRequest::Unmount));
    assert!(!r.close(DialogCloseRequest::Unmount));
}

#[test]
fn blur_does_not_dismiss_or_activate_and_paint_is_observational() {
    let mut r = ready();
    press(&mut r, KeyCode::Enter);
    r.event(Event::FocusLost);
    press(&mut r, KeyCode::Enter);
    press(&mut r, KeyCode::Esc);
    assert!(r.drawer.is_open());
    r.event(Event::FocusGained);
    let mut a = vec![];
    let mut b = vec![];
    r.paint(&mut a).unwrap();
    r.paint(&mut b).unwrap();
    assert_eq!(a, b);
    assert_eq!(r.drawer.focus(), Some(n(1)));
    r.shutdown();
    assert!(r.stack.is_empty());
    assert_eq!(r.drawer.focus(), None);
}
