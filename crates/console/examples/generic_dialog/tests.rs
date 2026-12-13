use super::recipe::Recipe;
use crossterm::event::{Event, KeyCode, KeyEvent, KeyModifiers};

fn keys(recipe: &mut Recipe, codes: &[KeyCode]) {
    for &code in codes {
        assert!(!recipe.event(Event::Key(KeyEvent::new(code, KeyModifiers::NONE))));
    }
}
fn screen(recipe: &Recipe) -> String {
    let mut bytes = vec![];
    recipe.paint(&mut bytes).unwrap();
    String::from_utf8(bytes).unwrap()
}

#[test]
fn fixture_reentry_is_committed_before_callback_and_old_completion_is_rejected() {
    let mut r = Recipe::new();
    keys(
        &mut r,
        &[
            KeyCode::Char('o'),
            KeyCode::Tab,
            KeyCode::Tab,
            KeyCode::Tab,
            KeyCode::Tab,
            KeyCode::Enter,
        ],
    );
    let text = screen(&r);
    assert!(text.contains("Opens:2 Actions:1 Closed:1 Last:Confirm"));
    assert!(text.contains("Stale:1"));
    assert!(text.contains("> Edit (keep open)"));
    keys(&mut r, &[KeyCode::Esc]);
    assert!(screen(&r).contains("Host:before Opens:2 Actions:1 Closed:2 Last:Escape"));
}

#[test]
fn fixture_foreign_escape_is_delivered_once_and_covered_unmount_keeps_foreign_focus() {
    let mut r = Recipe::new();
    keys(
        &mut r,
        &[KeyCode::Char('o'), KeyCode::BackTab, KeyCode::Enter],
    );
    assert!(screen(&r).contains("Host:foreign"));
    keys(&mut r, &[KeyCode::Esc]);
    assert!(screen(&r).contains("Host:dialog Opens:1 Actions:0 Closed:0"));
    keys(&mut r, &[KeyCode::Enter, KeyCode::Char('u')]);
    assert!(screen(&r).contains("Host:foreign Opens:1 Actions:0 Closed:1 Last:Unmount"));
    keys(&mut r, &[KeyCode::Esc]);
    assert!(screen(&r).contains("Host:none"));
    assert_eq!(r.shutdown(), 0);
}

#[test]
fn fixture_disabled_removed_empty_blurred_and_resize_never_invent_actions_or_reopen() {
    let mut r = Recipe::new();
    keys(&mut r, &[KeyCode::Tab, KeyCode::Char('d'), KeyCode::Enter]);
    assert!(screen(&r).contains("Host:trigger Opens:0"));
    keys(&mut r, &[KeyCode::Char('o'), KeyCode::Esc]);
    assert!(screen(&r).contains("Host:none Opens:1"));
    keys(
        &mut r,
        &[
            KeyCode::Char('d'),
            KeyCode::Tab,
            KeyCode::Tab,
            KeyCode::Enter,
            KeyCode::Char('v'),
            KeyCode::Esc,
        ],
    );
    assert!(screen(&r).contains("Host:none Opens:2"));
    keys(
        &mut r,
        &[
            KeyCode::Char('v'),
            KeyCode::Char('o'),
            KeyCode::Char('e'),
            KeyCode::Enter,
        ],
    );
    r.event(Event::FocusLost);
    assert!(screen(&r).contains("Active:false"));
    assert!(screen(&r).contains("> Panel (empty)"));
    r.resize(63, 11);
    assert!(screen(&r).contains("Closed:3 Last:Programmatic"));
    r.resize(80, 12);
    assert!(!r.is_open());
    assert!(screen(&r).contains("Actions:0"));
}
