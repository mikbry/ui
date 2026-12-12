use super::*;

fn key(
    r: &mut Recipe,
    name: &str,
    logical: Option<Key>,
    down: bool,
    repeat: bool,
    shift: bool,
) -> (bool, Option<Action>) {
    let physical = match name {
        "Tab" => RouterKey::Tab,
        "Escape" => RouterKey::Escape,
        other => RouterKey::Other(other.into()),
    };
    r.key(physical, logical, down, repeat, shift)
}
fn tap(r: &mut Recipe, name: &str, logical: Option<Key>) -> Option<Action> {
    let result = key(r, name, logical.clone(), true, false, false);
    assert!(result.0);
    assert!(key(r, name, logical, false, false, false).0);
    r.scene(r.viewport);
    result.1
}
fn click(r: &mut Recipe, point: Point) -> Option<Action> {
    r.pointer_move(point);
    assert!(r.pointer(true).0);
    let result = r.pointer(false);
    r.scene(r.viewport);
    result.1
}
fn open(r: &mut Recipe) {
    tap(r, "Tab", None);
    assert!(r.focus_is_trigger(0));
    tap(r, "Enter", Some(Key::Enter));
    assert!(r.is_open(0));
}

#[test]
fn shared_navigation_skips_disabled_wraps_and_confirms_once_with_focus_return() {
    let mut r = Recipe::default();
    open(&mut r);
    assert_eq!(r.selected(0), Some(0));
    tap(&mut r, "ArrowDown", Some(Key::Down));
    assert_eq!(r.selected(0), Some(2));
    tap(&mut r, "ArrowDown", Some(Key::Down));
    assert_eq!(r.selected(0), Some(0));
    tap(&mut r, "ArrowUp", Some(Key::Up));
    assert_eq!(r.selected(0), Some(2));
    assert_eq!(
        tap(&mut r, "Space", Some(Key::Space)),
        Some(Action { mount: 0, index: 2 })
    );
    assert!(!r.is_open(0) && !r.overlay_open());
    assert!(r.focus_is_trigger(0));
    assert!(!key(&mut r, "Space", Some(Key::Space), false, false, false).0);
}

#[test]
fn opening_key_repeat_does_not_confirm_or_reopen_after_dismissal() {
    let mut r = Recipe::default();
    tap(&mut r, "Tab", None);
    key(&mut r, "Enter", Some(Key::Enter), true, false, false);
    for _ in 0..3 {
        assert_eq!(
            key(&mut r, "Enter", Some(Key::Enter), true, true, false),
            (true, None)
        );
    }
    assert!(r.is_open(0));
    tap(&mut r, "Escape", None);
    assert!(r.focus_is_trigger(0));
    assert_eq!(
        key(&mut r, "Enter", Some(Key::Enter), true, true, false),
        (true, None)
    );
    assert!(!r.is_open(0));
    assert!(key(&mut r, "Enter", Some(Key::Enter), false, false, false).0);
}

#[test]
fn pointer_disabled_rows_drag_outside_and_outside_dismiss_use_router_capture() {
    let mut r = Recipe::default();
    let trigger = r.trigger_rect(0).unwrap().center();
    click(&mut r, trigger);
    let disabled = r.row_rect(0, 1).unwrap().center();
    assert_eq!(click(&mut r, disabled), None);
    assert!(r.is_open(0));
    let row = r.row_rect(0, 2).unwrap().center();
    r.pointer_move(row);
    r.pointer(true);
    assert!(r.gesture_owned());
    assert!(r
        .pointer_move(Point::new(639.0, 359.0))
        .routed
        .is_consumed());
    assert_eq!(r.pointer(false), (true, None));
    assert!(!r.gesture_owned());
    assert_eq!(click(&mut r, row), Some(Action { mount: 0, index: 2 }));
    assert!(r.focus_is_trigger(0));
    click(&mut r, trigger);
    let host = r.rect(r.after).unwrap().center();
    // Outside press dismisses; neither press nor release clicks through.
    assert_eq!(click(&mut r, host), None);
    assert!(!r.overlay_open());
    assert_eq!(r.host_actions, 0);
    click(&mut r, host);
    assert_eq!(r.host_actions, 1);
}

#[test]
fn tab_uses_normal_enabled_router_rows_then_exits_to_next_host_trigger() {
    let mut r = Recipe::default();
    open(&mut r);
    tap(&mut r, "Tab", None);
    assert_eq!(r.selected(0), Some(2));
    tap(&mut r, "Tab", None);
    assert!(!r.is_open(0));
    assert!(r.focus_is_trigger(1));
    tap(&mut r, "Enter", Some(Key::Enter));
    key(&mut r, "Tab", None, true, false, true);
    key(&mut r, "Tab", None, false, false, true);
    assert!(!r.is_open(1));
    assert!(r.focus_is_trigger(0));
}

#[test]
fn tab_continues_from_the_selected_row_after_pointer_open_and_arrow_repeat() {
    let mut r = Recipe::default();
    let trigger = r.trigger_rect(0).unwrap().center();
    click(&mut r, trigger);
    assert_eq!(r.selected(0), Some(0));
    tap(&mut r, "Tab", None);
    assert_eq!(r.selected(0), Some(2));
    key(&mut r, "ArrowDown", Some(Key::Down), true, false, false);
    assert_eq!(r.selected(0), Some(0));
    key(&mut r, "ArrowDown", Some(Key::Down), true, true, false);
    assert_eq!(r.selected(0), Some(2));
    key(&mut r, "ArrowDown", Some(Key::Down), false, false, false);
    tap(&mut r, "Tab", None);
    assert!(!r.overlay_open() && r.focus_is_trigger(1));
}

#[test]
fn arrow_focus_is_the_start_of_the_next_tab_in_either_direction() {
    for shift in [false, true] {
        let mut r = Recipe::default();
        open(&mut r);
        tap(&mut r, "ArrowDown", Some(Key::Down));
        assert_eq!(r.selected(0), Some(2));
        if shift {
            tap(&mut r, "ArrowUp", Some(Key::Up));
            assert_eq!(r.selected(0), Some(0));
        }
        assert_eq!(key(&mut r, "Tab", None, true, false, shift).1, None);
        key(&mut r, "Tab", None, false, false, shift);
        assert!(!r.is_open(0) && !r.overlay_open());
        if shift {
            assert_eq!(r.focus, Some(r.after));
            tap(&mut r, "Enter", Some(Key::Enter));
            assert_eq!(r.host_actions, 1);
        } else {
            assert!(r.focus_is_trigger(1));
            tap(&mut r, "Enter", Some(Key::Enter));
            assert!(r.is_open(1));
        }
    }
}

#[test]
fn blur_with_a_missing_release_allows_a_fresh_activation_but_never_a_repeat() {
    for (name, logical) in [("Enter", Key::Enter), ("Space", Key::Space)] {
        let mut r = Recipe::default();
        tap(&mut r, "Tab", None);
        assert_eq!(
            key(&mut r, name, Some(logical.clone()), true, false, false),
            (true, None)
        );
        assert!(r.is_open(0));
        r.focus_lost();
        assert!(!r.overlay_open() && r.focus.is_none());
        // The key-up was delivered to another application. No release here.
        tap(&mut r, "Tab", None);
        assert!(r.focus_is_trigger(0));
        for _ in 0..3 {
            assert_eq!(
                key(&mut r, name, Some(logical.clone()), true, true, false).1,
                None
            );
            assert!(!r.overlay_open() && r.focus_is_trigger(0));
        }
        assert_eq!(
            key(&mut r, name, Some(logical.clone()), true, false, false),
            (true, None)
        );
        assert!(r.is_open(0));
        for repeat in [false, true, true] {
            assert_eq!(
                key(&mut r, name, Some(logical.clone()), true, repeat, false),
                (true, None)
            );
            assert!(r.is_open(0));
        }
        assert_eq!(
            key(&mut r, name, Some(logical.clone()), false, false, false),
            (true, None)
        );
        assert_eq!(
            tap(&mut r, name, Some(logical)),
            Some(Action { mount: 0, index: 0 })
        );
        assert!(r.focus_is_trigger(0) && !r.overlay_open());
    }
}

#[test]
fn a_physical_activation_key_without_logical_content_never_acts() {
    let mut r = Recipe::default();
    tap(&mut r, "Tab", None);
    for down in [true, false] {
        assert_eq!(key(&mut r, "Enter", None, down, false, false).1, None);
        assert!(r.focus_is_trigger(0) && !r.overlay_open());
    }
    tap(&mut r, "Enter", Some(Key::Enter));
    for repeat in [false, true] {
        assert_eq!(
            key(&mut r, "Enter", None, true, repeat, false),
            (true, None)
        );
        assert!(r.is_open(0));
        assert_eq!(r.selected(0), Some(0));
    }
    assert_eq!(
        key(&mut r, "Enter", None, false, false, false),
        (true, None)
    );
    assert_eq!(
        tap(&mut r, "Enter", Some(Key::Enter)),
        Some(Action { mount: 0, index: 0 })
    );
}

#[test]
fn empty_and_all_disabled_menus_are_inert_and_dismissible() {
    let mut r = Recipe::new([vec![], vec![("Unavailable", true)]]);
    open(&mut r);
    assert_eq!(tap(&mut r, "Enter", Some(Key::Enter)), None);
    assert!(r.is_open(0));
    tap(&mut r, "Escape", None);
    tap(&mut r, "Tab", None);
    tap(&mut r, "Enter", Some(Key::Enter));
    assert_eq!(r.selected(1), None);
    let point = r.row_rect(1, 0).unwrap().center();
    assert_eq!(click(&mut r, point), None);
    assert_eq!(tap(&mut r, "Space", Some(Key::Space)), None);
    assert!(r.is_open(1));
    tap(&mut r, "Tab", None);
    assert!(!r.overlay_open());
}

#[test]
fn mounting_hiding_blur_resize_and_queued_releases_do_not_transfer_capture() {
    let mut r = Recipe::default();
    open(&mut r);
    let row = r.row_rect(0, 0).unwrap().center();
    r.pointer_move(row);
    r.pointer(true);
    r.set_visible(0, false);
    r.set_visible(0, true);
    assert!(r.router.armed().is_none() && !r.overlay_open());
    assert_eq!(r.pointer(false).1, None);
    assert!(!r.gesture_owned());
    assert!(!r.is_open(1));
    let trigger = r.trigger_rect(0).unwrap().center();
    click(&mut r, trigger);
    r.pointer_move(r.row_rect(0, 0).unwrap().center());
    r.pointer(true);
    r.scene(Size::new(640.0, 280.0));
    assert!(r.router.armed().is_none());
    assert_eq!(r.pointer(false).1, None);
    assert!(!r.gesture_owned());
    assert!(
        r.panel_rect(0).origin.y < 140.0,
        "anchored surface flips above"
    );
    r.focus_lost();
    assert!(!r.overlay_open() && !r.is_open(0));
    r.scene(Size::new(300.0, 200.0));
    assert!(r.hits.is_empty());
    key(&mut r, "Tab", None, true, false, false);
    assert!(r.focus.is_none());
    r.scene(Size::new(640.0, 360.0));
    assert!(!r.overlay_open());
}

#[test]
fn covered_mount_never_acts_and_deferred_callback_can_reenter_after_close() {
    use std::{cell::RefCell, rc::Rc};
    let r = Rc::new(RefCell::new(Recipe::default()));
    open(&mut r.borrow_mut());
    // A second independent surface is pushed above the first, not a submenu.
    {
        let mut r = r.borrow_mut();
        let m = &mut r.mounts[1];
        m.menu.open();
        let panel = m.panel;
        let rows = m.rows.clone();
        let overlay = m.overlay;
        let trigger = m.trigger;
        OverlayBinding::new(overlay, trigger).open(&mut r.router, panel, rows);
        r.scene(Size::new(640.0, 360.0));
    }
    let action = tap(&mut r.borrow_mut(), "Enter", Some(Key::Enter)).unwrap();
    assert_eq!(action, Action { mount: 1, index: 0 });
    assert!(r.borrow().is_open(0));
    assert!(!r.borrow().is_open(1));
    // A real callback can borrow again, remove the covered mount and rebuild.
    let callback = |action: Action| {
        assert_eq!(action.mount, 1);
        let mut r = r.borrow_mut();
        r.set_visible(0, false);
        r.set_visible(1, false);
        assert!(!r.gesture_owned() && !r.overlay_open());
    };
    callback(action);
    assert!(r.borrow().focus.is_none());
    let mut other = Recipe::default();
    assert_eq!(other.pointer(false).1, None);
    assert!(!other.overlay_open());
}

#[test]
fn stale_cursor_and_key_releases_cannot_reactivate_a_remounted_trigger() {
    let mut r = Recipe::default();
    tap(&mut r, "Tab", None);
    key(&mut r, "Enter", Some(Key::Enter), true, false, false);
    assert!(r.is_open(0));
    r.set_visible(0, false);
    r.set_visible(0, true);
    assert_eq!(
        key(&mut r, "Enter", Some(Key::Enter), false, false, false),
        (true, None)
    );
    assert!(!r.overlay_open());
    let trigger = r.trigger_rect(0).unwrap().center();
    r.pointer_move(trigger);
    r.cancel_pointer();
    assert_eq!(r.pointer(true), (false, None));
    assert_eq!(r.pointer(false).1, None);
    assert!(!r.gesture_owned() && !r.overlay_open());
    click(&mut r, trigger);
    assert!(r.is_open(0));
}

#[test]
fn hiding_an_empty_open_mount_clears_its_panel_focus() {
    let mut r = Recipe::new([vec![], vec![]]);
    open(&mut r);
    assert_eq!(r.focus, Some(r.mounts[0].overlay));
    r.set_visible(0, false);
    assert!(r.focus.is_none() && !r.overlay_open());
}

#[test]
fn arrows_on_the_following_host_button_do_not_activate_it() {
    let mut r = Recipe::default();
    for _ in 0..3 {
        tap(&mut r, "Tab", None);
    }
    assert_eq!(r.focus, Some(r.after));
    assert_eq!(
        key(&mut r, "ArrowDown", Some(Key::Down), true, false, false),
        (false, None)
    );
    key(&mut r, "ArrowDown", Some(Key::Down), false, false, false);
    assert_eq!(r.host_actions, 0);
    tap(&mut r, "Enter", Some(Key::Enter));
    assert_eq!(r.host_actions, 1);
}

#[test]
fn changing_another_mount_preserves_the_active_gesture_then_own_teardown_disarms_it() {
    let mut r = Recipe::default();
    let trigger = r.trigger_rect(0).unwrap().center();
    r.pointer_move(trigger);
    r.pointer(true);
    let armed = r.router.armed();
    r.set_visible(1, false);
    assert_eq!(r.router.armed(), armed);
    r.pointer(false);
    r.scene(r.viewport);
    assert!(r.is_open(0));
    r.set_visible(1, true);
    let row = r.row_rect(0, 0).unwrap().center();
    r.pointer_move(row);
    r.pointer(true);
    r.set_visible(0, false);
    assert!(r.router.armed().is_none());
    assert_eq!(r.pointer(false).1, None);
    assert!(!r.gesture_owned() && !r.overlay_open());
    let other = r.trigger_rect(1).unwrap().center();
    click(&mut r, other);
    assert!(r.is_open(1));
    assert_eq!(r.selected(1), Some(0));
}
