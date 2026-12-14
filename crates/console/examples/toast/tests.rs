use super::*;
use mikui_console::terminal_text::column_width;

const ACTIVE_CAP: usize = ConsoleToastStack::ACTIVE_CAP;
const VISIBLE_CAP: usize = ConsoleToastStack::VISIBLE_CAP;

fn ready() -> Recipe {
    let mut recipe = Recipe::new();
    recipe.resize(80, 12);
    recipe
}

fn press(recipe: &mut Recipe, code: KeyCode) {
    assert!(!recipe.event(
        Event::Key(KeyEvent::new(code, KeyModifiers::NONE)),
        Instant::now()
    ));
}

#[test]
fn deadlines_survive_read_compaction_browse_blur_and_suspension() {
    let now = Instant::now();
    let deadline = now + EXPIRY;
    let mut recipe = ready();
    let persistent = recipe.push(ToastVariant::Success, "keep", None);
    let timed = recipe.push(ToastVariant::Warning, "expire", Some(deadline));
    recipe.selected = Some(timed);
    press(&mut recipe, KeyCode::Char('r'));
    press(&mut recipe, KeyCode::Char('m'));
    assert_eq!(recipe.next_deadline(), Some(deadline));
    recipe.event(Event::FocusLost, now);
    recipe.resize(1, 1);
    assert!(!recipe.expire(deadline - Duration::from_nanos(1)));
    assert!(recipe.expire(deadline));
    assert_eq!(recipe.toasts.stack().active()[0].id, persistent);
    assert_eq!(recipe.expired, 1);
    assert!(recipe.toasts.stack().history()[0].read);
    assert!(!recipe.toasts.stack().history()[0].minimised);
    assert_eq!(recipe.next_deadline(), None);
    assert!(!recipe.expire(deadline + EXPIRY));
    recipe.resize(80, 12);
    recipe.event(Event::FocusGained, now);
    assert_eq!(recipe.selected, None);
    assert_eq!(recipe.host, None);
}

#[test]
fn batched_expiry_and_capacity_eviction_drop_only_the_named_deadlines() {
    let mut recipe = ready();
    let now = Instant::now();
    let old = recipe.push(ToastVariant::Info, "evicted", Some(now));
    for _ in 1..ACTIVE_CAP {
        recipe.push(ToastVariant::Info, "persistent", None);
    }
    recipe.push(ToastVariant::Warning, "due first", Some(now + EXPIRY));
    let due_second = recipe.push(ToastVariant::Warning, "due second", Some(now + EXPIRY));
    assert_eq!(recipe.next_deadline(), Some(now + EXPIRY));
    assert!(!recipe.expire(now), "eviction removed the old deadline");
    assert!(!recipe.apply(ToastTarget::Dismiss(old)));
    recipe.selected = Some(due_second);
    recipe.expire(now + EXPIRY);
    assert_eq!(recipe.expired, 2);
    assert_eq!(recipe.toasts.stack().active().len(), ACTIVE_CAP - 2);
    assert_eq!(recipe.next_deadline(), None);
    assert_eq!(recipe.toasts.stack().history()[0].id, due_second);
    assert!(recipe
        .toasts
        .stack()
        .active()
        .iter()
        .all(|toast| toast.message == "persistent"));
    assert!(
        recipe.selected.is_some(),
        "an original visible row survives both expirations"
    );
}

#[test]
fn arrival_and_unfocused_expiry_preserve_every_host_stop() {
    for host in [Some(0), Some(1), Some(2), None] {
        let mut recipe = ready();
        recipe.host = host;
        let now = Instant::now();
        recipe.push(ToastVariant::Info, "timed", Some(now));
        recipe.expire(now);
        assert_eq!(recipe.host, host);
        assert_eq!(recipe.selected, None);
    }
}

#[test]
fn stable_actions_cleanup_before_reentrant_host_replacement() {
    let mut recipe = ready();
    recipe.host = Some(2);
    let deadline = Instant::now();
    let old = recipe.push(ToastVariant::Destructive, "old", Some(deadline));
    recipe.selected = Some(old);
    recipe.replace(old);
    let new = recipe.toasts.stack().active()[0].id;
    assert_ne!(old, new);
    assert_eq!(recipe.actions, 1);
    assert_eq!(recipe.host, Some(2));
    assert_eq!(recipe.selected, None, "replacement must not inherit cursor");
    assert_eq!(recipe.next_deadline(), None);
    recipe.replace(old); // recursive or saved dispatch from the previous life
    assert!(!recipe.apply(ToastTarget::ToggleMinimise(old)));
    assert!(!recipe.expire(deadline));
    assert_eq!(recipe.toasts.stack().active()[0].id, new);
    assert_eq!(recipe.actions, 1);
    assert_eq!(recipe.toasts.stack().history().len(), 1);
    assert!(!recipe.toasts.stack().active()[0].minimised);
}

#[test]
fn host_action_can_reenter_after_cleanup_without_touching_the_new_lifetime() {
    let mut recipe = ready();
    let now = Instant::now();
    let old = recipe.push(ToastVariant::Warning, "old", Some(now));
    recipe.selected = Some(old);
    assert!(recipe.action(old, |host| {
        assert_eq!(host.selected, None);
        assert_eq!(host.next_deadline(), None);
        assert!(!host.action(old, |_| panic!("old callback replayed")));
        let next = host.push(ToastVariant::Info, "next", Some(now + EXPIRY));
        host.selected = Some(next); // explicit host focus, not inherited
        assert!(host.action(next, |nested| {
            nested.push(ToastVariant::Success, "nested", Some(now + EXPIRY * 2));
            nested.host = Some(2); // explicit host redirect survives outer dispatch
        }));
    }));
    assert_eq!(recipe.toasts.stack().active().len(), 1);
    assert_eq!(recipe.toasts.stack().active()[0].message, "nested");
    assert_eq!(recipe.next_deadline(), Some(now + EXPIRY * 2));
    assert_eq!(recipe.host, Some(2));
    assert_eq!(recipe.selected, None);
    assert!(!recipe.expire(now + EXPIRY));
    assert!(recipe.expire(now + EXPIRY * 2));
    assert_eq!(recipe.expired, 1);
}

#[test]
fn browse_local_input_and_expiry_recover_only_original_visible_survivors() {
    let now = Instant::now();
    let mut recipe = ready();
    let older = recipe.push(ToastVariant::Info, "older", None);
    let middle = recipe.push(ToastVariant::Warning, "middle", Some(now));
    let newer = recipe.push(ToastVariant::Success, "newer", None);
    press(&mut recipe, KeyCode::Char('b'));
    assert_eq!(recipe.selected, Some(newer));
    press(&mut recipe, KeyCode::Down);
    assert_eq!(recipe.selected, Some(middle));
    recipe.expire(now);
    assert_eq!(recipe.selected, Some(older), "equal distance prefers older");
    press(&mut recipe, KeyCode::Char('t'));
    press(&mut recipe, KeyCode::Char('n'));
    press(&mut recipe, KeyCode::Char('q'));
    assert_eq!(
        recipe.toasts.stack().active().len(),
        2,
        "browse owns background shortcuts"
    );
    press(&mut recipe, KeyCode::Esc);
    assert_eq!(
        recipe.toasts.stack().active().len(),
        2,
        "Escape leaves, without dismissal"
    );
    assert_eq!(recipe.selected, None);
    recipe.selected = Some(newer);
    press(&mut recipe, KeyCode::Tab);
    assert_eq!(recipe.host, Some(1));
    recipe.selected = Some(older);
    press(&mut recipe, KeyCode::BackTab);
    assert_eq!(recipe.host, Some(0));
    recipe.selected = Some(older);
    for kind in [KeyEventKind::Repeat, KeyEventKind::Release] {
        let mut key = KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE);
        key.kind = kind;
        recipe.event(Event::Key(key), now);
    }
    recipe.event(
        Event::Key(KeyEvent::new(KeyCode::Char('x'), KeyModifiers::CONTROL)),
        now,
    );
    assert_eq!(recipe.actions, 0);
    assert_eq!(recipe.toasts.stack().active().len(), 2);
}

#[test]
fn bounded_overflow_and_narrow_viewport_preserve_model_and_deadlines() {
    let mut recipe = ready();
    press(&mut recipe, KeyCode::Char('v'));
    assert_eq!(recipe.toasts.stack().active().len(), ACTIVE_CAP);
    assert_eq!(recipe.toasts.stack().history()[0].message, "Burst 1");
    assert_eq!(recipe.visible().len(), VISIBLE_CAP);
    let newest = recipe.visible()[0];
    assert_eq!(
        recipe.toasts.stack().active().last().unwrap().message,
        "Burst 9"
    );
    recipe.selected = Some(newest);
    let deadline = Instant::now() + EXPIRY;
    let timed = recipe.push(ToastVariant::Warning, "timed", Some(deadline));
    assert_eq!(recipe.selected, Some(newest));
    recipe.resize(28, 9);
    assert_eq!(recipe.visible(), [timed]);
    assert_eq!(
        recipe.selected, None,
        "hidden row cannot keep browse cursor"
    );
    recipe.resize(0, 0);
    assert_eq!(recipe.toasts.stack().active().len(), ACTIVE_CAP);
    assert_eq!(recipe.next_deadline(), Some(deadline));
    recipe.resize(80, 12);
    assert_eq!(recipe.selected, None);
    recipe.expire(deadline);
    assert!(!recipe.toasts.stack().active().iter().any(|t| t.id == timed));
    for _ in 0..60 {
        recipe.push(ToastVariant::Info, "overflow", None);
    }
    assert_eq!(
        recipe.toasts.stack().history().len(),
        mikui_core::headless::toast::HISTORY_CAP
    );
    assert_eq!(recipe.seen.len(), ACTIVE_CAP);
    assert_eq!(recipe.next_deadline(), None);
}

#[test]
fn status_observation_does_not_replay_on_read_history_resize_or_paint() {
    let mut recipe = ready();
    let a = recipe.push(ToastVariant::Info, "same", None);
    let b = recipe.push(ToastVariant::Info, "same", None);
    assert_eq!(recipe.announcements, 2);
    recipe.apply(ToastTarget::MarkRead(a));
    recipe.apply(ToastTarget::ToggleMinimise(b));
    recipe.apply(ToastTarget::Dismiss(b));
    recipe.toasts.toggle_history_visible();
    recipe.resize(28, 9);
    recipe.paint(&mut Vec::new()).unwrap();
    assert_eq!(recipe.announcements, 2);
    assert_eq!(recipe.latest, "Info same");
    recipe.toasts.clear_history();
    let read = recipe
        .toasts
        .push(ToastVariant::Warning, "already read", None);
    recipe.toasts.apply(ToastTarget::MarkRead(read));
    recipe.sync(&[]);
    assert_eq!(recipe.announcements, 2);
    recipe.push(ToastVariant::Success, "new", None);
    assert_eq!(recipe.announcements, 3);
    assert_eq!(recipe.latest, "Success new");
}

#[test]
fn resizing_clips_the_announcement_at_whole_clusters_without_replaying_it() {
    let mut recipe = ready();
    recipe.push(ToastVariant::Info, "e\u{301}👩🏽‍💻", None);
    let prefix = "Announcements:1 Latest:Info e\u{301}";
    for (columns, suffix) in [(31, ""), (32, "👩🏽‍💻"), (31, "")] {
        recipe.resize(columns, 9);
        let mut bytes = Vec::new();
        recipe.paint(&mut bytes).unwrap();
        let text = String::from_utf8(bytes).unwrap();
        assert!(text.contains(&format!("{prefix}{suffix}\x1b")));
        assert_eq!(recipe.announcements, 1);
    }
}

#[test]
fn independent_owner_has_no_stale_actions_deadlines_or_announcements() {
    let mut first = ready();
    let now = Instant::now();
    first.push(ToastVariant::Warning, "timed", Some(now));
    first.selected = first.visible().first().copied();
    let mut second = ready();
    assert_eq!(second.selected, None);
    assert_eq!(second.host, Some(0));
    assert_eq!(second.announcements, 0);
    assert_eq!(second.next_deadline(), None);
    first.expire(now);
    second.push(ToastVariant::Success, "independent", None);
    assert_eq!(first.toasts.stack().active().len(), 0);
    assert_eq!(second.toasts.stack().active().len(), 1);
}

#[test]
fn emitted_rows_are_cell_bounded_sanitized_and_errors_propagate() {
    let mut recipe = ready();
    recipe.push(ToastVariant::Info, "界👩‍💻e\u{301}\n\r\x1b[2J\tend", None);
    for (columns, rows) in [
        (0, 0),
        (1, 1),
        (2, 2),
        (27, 8),
        (28, 9),
        (80, 12),
        (u16::MAX, u16::MAX),
    ] {
        recipe.resize(columns, rows);
        let mut bytes = Vec::new();
        recipe.paint(&mut bytes).unwrap();
        let text = String::from_utf8(bytes).unwrap();
        assert!(!text.contains('\n'));
        assert!(!text.contains('\r'));
        assert!(!text.contains('\t'));
        let mut remaining = text.strip_prefix("\x1b[2J").unwrap();
        while !remaining.is_empty() {
            let after_csi = remaining.strip_prefix("\x1b[").unwrap();
            let (coordinates, tail) = after_csi.split_once('H').unwrap();
            let (y, x) = coordinates.split_once(';').unwrap();
            assert_eq!(x, "1");
            assert!(y.parse::<u16>().unwrap() < rows);
            let end = tail.find('\x1b').unwrap_or(tail.len());
            let line = &tail[..end];
            assert!(column_width(line) < usize::from(columns));
            remaining = &tail[end..];
        }
    }
    struct Broken;
    impl Write for Broken {
        fn write(&mut self, _: &[u8]) -> io::Result<usize> {
            Err(io::Error::other("broken output"))
        }
        fn flush(&mut self) -> io::Result<()> {
            Err(io::Error::other("broken flush"))
        }
    }
    assert!(recipe.paint(&mut Broken).is_err());
}
