use super::*;
fn key(r: &mut Recipe, logical: &str, shift: bool) -> (bool, Option<Change>) {
    let physical = match logical {
        "Tab" => RouterKey::Tab,
        "Escape" => RouterKey::Escape,
        s => RouterKey::Other(s.into()),
    };
    let out = r.key(physical.clone(), Some(logical), true, false, shift);
    r.key(physical, Some(logical), false, false, shift);
    r.scene(r.viewport);
    out
}
fn click(r: &mut Recipe, p: Point) -> Option<Change> {
    r.pointer_move(p);
    assert!(r.pointer(true).0);
    let out = r.pointer(false);
    r.scene(r.viewport);
    out.1
}
fn day(r: &Recipe, i: usize, date: CalendarDate) -> Point {
    r.regions(i)
        .unwrap()
        .days
        .iter()
        .find(|d| d.date == date)
        .unwrap()
        .button
        .visual_rect
        .center()
}
#[test]
fn shared_navigation_selection_clear_and_idempotent_value_changes() {
    let mut r = Recipe::default();
    key(&mut r, "Tab", false);
    assert!(r.focus_is_trigger(0));
    key(&mut r, "Enter", false);
    assert!(r.is_open(0));
    key(&mut r, "ArrowRight", false);
    assert_eq!(r.state(0).active, date(2, 1));
    key(&mut r, "ArrowDown", false);
    assert_eq!(r.state(0).active, date(2, 8));
    assert_eq!(
        key(&mut r, "Enter", false).1,
        Some(Change {
            mount: 0,
            value: Some(date(2, 8))
        })
    );
    assert!(!r.is_open(0) && r.focus_is_trigger(0));
    key(&mut r, " ", false);
    key(&mut r, "ArrowRight", false);
    key(&mut r, "Escape", false);
    key(&mut r, "ArrowDown", false);
    assert_eq!(r.state(0).active, date(2, 8));
    assert_eq!(key(&mut r, "Enter", false).1, None);
    assert!(!r.is_open(0));
    r.open(0);
    let clear = r.clear_rect(0).unwrap().center();
    assert_eq!(
        click(&mut r, clear),
        Some(Change {
            mount: 0,
            value: None
        })
    );
    assert!(r.focus_is_trigger(0));
    r.open(0);
    assert_eq!(click(&mut r, clear), None);
    assert!(!r.is_open(0));
}
#[test]
fn tab_uses_one_roving_date_skips_disabled_controls_and_leaves_popup() {
    let mut r = Recipe::default();
    r.open(0);
    key(&mut r, "ArrowRight", false); // February, both month controls enabled
    key(&mut r, "Tab", true);
    assert_eq!(r.focus, Some(r.mounts[0].previous));
    key(&mut r, "Tab", false);
    assert_eq!(r.focus, Some(r.mounts[0].day()));
    key(&mut r, "Tab", false);
    assert_eq!(r.focus, Some(r.mounts[0].next));
    assert!(!r.state(0).focused);
    key(&mut r, "Tab", false);
    assert_eq!(r.focus, Some(r.mounts[0].clear));
    key(&mut r, "Tab", false);
    assert!(!r.is_open(0) && r.focus_is_trigger(1));
    r.open(0);
    key(&mut r, "Tab", true); // previous
    key(&mut r, "Tab", true);
    assert!(!r.is_open(0) && r.focus_is_after());
    r.open(0);
    key(&mut r, "PageUp", false); // January, previous disabled
    key(&mut r, "Tab", true);
    assert!(!r.is_open(0) && r.focus_is_after());
}
#[test]
fn pointer_focus_then_tab_and_keyboard_selection() {
    let mut r = Recipe::default();
    let p = r.trigger_rect(0).unwrap().center();
    click(&mut r, p);
    let p = day(&r, 0, date(1, 20));
    r.pointer_move(p);
    r.pointer(true);
    assert_eq!(r.state(0).active, date(1, 20));
    assert!(r.state(0).focused);
    r.cancel_pointer();
    r.pointer(false);
    key(&mut r, "Tab", false);
    assert_eq!(r.focus, Some(r.mounts[0].next));
    key(&mut r, "Enter", false);
    assert_eq!(r.state(0).active, date(2, 20));
    key(&mut r, "Tab", true);
    assert!(r.state(0).focused);
    assert_eq!(
        key(&mut r, " ", false).1,
        Some(Change {
            mount: 0,
            value: Some(date(2, 20))
        })
    );
}
#[test]
fn disabled_silhouettes_range_repair_and_navigation_clamps() {
    let mut r = Recipe::default();
    r.open(0);
    let disabled = day(&r, 0, date(1, 14));
    assert_eq!(click(&mut r, disabled), None);
    assert!(r.is_open(0));
    assert_eq!(r.state(0).selected, None);
    key(&mut r, "PageDown", false);
    key(&mut r, "PageDown", false);
    assert_eq!(r.state(0).active, date(3, 3));
    key(&mut r, "ArrowRight", false);
    assert_eq!(r.state(0).active, date(3, 3));
    r.select(0, Some(date(2, 29)));
    r.open(0);
    r.set_disabled(0, true);
    assert!(!r.is_open(0));
    assert!(!r.open(0));
    assert_eq!(r.select(0, None), None);
    assert_eq!(r.select(0, Some(date(1, 20))), None);
    assert_eq!(
        r.set_range(0, CalendarRange::new(date(2, 20), date(2, 22)).unwrap()),
        Some(Change {
            mount: 0,
            value: None
        })
    );
    assert_eq!(r.state(0).active, date(2, 22));
    r.set_disabled(0, false);
    assert!(!r.is_open(0));
    r.open(0);
    assert!(r.regions(0).unwrap().previous.hit_rect.is_none());
    assert!(r.regions(0).unwrap().next.hit_rect.is_none());
    key(&mut r, "Tab", false);
    assert_eq!(r.focus, Some(r.mounts[0].clear));
}
#[test]
fn outside_press_is_consumed_and_cannot_open_another_mount() {
    let mut r = Recipe::default();
    r.open(0);
    let other = r.trigger_rect(1).unwrap().center();
    assert_eq!(click(&mut r, other), None);
    assert!(!r.is_open(0) && !r.is_open(1));
    assert!(r.focus_is_trigger(0));
    click(&mut r, other);
    assert!(r.is_open(1));
    let host = r.rect(r.after).unwrap().center();
    click(&mut r, host);
    assert_eq!(r.host_actions, 0);
    click(&mut r, host);
    assert_eq!(r.host_actions, 1);
}
#[test]
fn covered_owner_close_or_disable_never_steals_focus_and_top_dismisses_once() {
    let mut r = Recipe::default();
    r.open(0);
    r.open(1);
    let focus = r.focus;
    r.select(0, Some(date(2, 29)));
    assert!(!r.is_open(0) && r.is_open(1));
    assert_eq!(r.focus, focus);
    r.scene(VIEWPORT);
    key(&mut r, "Escape", false);
    assert!(!r.is_open(1));
    assert!(r.focus_is_trigger(1));
    r.open(0);
    r.open(1);
    key(&mut r, "Escape", false);
    assert!(r.is_open(0) && !r.is_open(1));
    assert_eq!(r.focus, Some(r.mounts[0].day()));
    key(&mut r, "Escape", false);
    assert!(!r.is_open(0));
    r.open(0);
    r.open(1);
    let focus = r.focus;
    r.set_disabled(0, true);
    assert!(r.is_open(1));
    assert_eq!(r.focus, focus);
}
#[test]
fn foreign_top_entry_suspends_picker_and_escape_never_falls_through() {
    let mut r = Recipe::default();
    r.open(0);
    let foreign = NodeId::from_raw(900, 0);
    r.router
        .push_modal(foreign, Rect::new(Point::new(0.0, 0.0), VIEWPORT), vec![]);
    let before = r.state(0);
    key(&mut r, "ArrowRight", false);
    assert_eq!(r.state(0).active, before.active);
    key(&mut r, "Enter", false);
    assert_eq!(r.state(0).selected, None);
    key(&mut r, "Escape", false);
    assert!(r.is_open(0));
    key(&mut r, "Tab", false);
    assert_eq!(r.focus, Some(r.mounts[0].next));
    key(&mut r, "Escape", false);
    assert!(!r.is_open(0));
}
#[test]
fn stale_pointer_release_after_drag_navigation_resize_hide_and_blur_is_inert() {
    for cancel in 0..6 {
        let mut r = Recipe::default();
        r.open(0);
        let p = day(&r, 0, date(1, 20));
        r.pointer_move(p);
        r.pointer(true);
        assert!(r.gesture_owned());
        match cancel {
            0 => {
                r.pointer_move(Point::new(-1.0, -1.0));
            }
            1 => {
                key(&mut r, "ArrowRight", false);
            }
            2 => {
                r.scene(Size::new(900.0, 660.0));
            }
            3 => {
                r.set_visible(0, false);
                r.set_visible(0, true);
                r.open(0);
            }
            4 => r.focus_lost(),
            _ => {
                r.cancel_pointer();
                r.pointer_move(p);
            }
        }
        if cancel != 4 {
            assert!(r.gesture_owned(), "owned until release {cancel}");
        }
        assert_eq!(r.pointer(false).1, None, "stale activation {cancel}");
        assert!(!r.gesture_owned());
        assert_eq!(r.state(0).selected, None);
    }
}
#[test]
fn held_physical_keys_survive_dismissal_remount_and_missing_release_after_blur() {
    for logical in ["Enter", " "] {
        let mut r = Recipe::default();
        key(&mut r, "Tab", false);
        let p = RouterKey::Other(logical.into());
        assert!(r.key(p.clone(), Some(logical), true, false, false).0);
        assert!(r.is_open(0));
        r.key(p.clone(), Some(logical), true, true, false);
        assert_eq!(r.state(0).selected, None);
        key(&mut r, "Escape", false);
        r.set_visible(0, false);
        r.set_visible(0, true);
        key(&mut r, "Tab", false);
        r.key(p.clone(), Some(logical), true, false, false);
        assert!(!r.is_open(0));
        r.focus_lost();
        key(&mut r, "Tab", false);
        assert!(r.key(p.clone(), Some(logical), true, true, false).0);
        assert!(!r.is_open(0));
        r.key(p.clone(), Some(logical), true, false, false);
        assert!(r.is_open(0));
        r.key(p.clone(), Some(logical), false, false, false);
        assert_eq!(r.key(p.clone(), None, true, false, false).1, None);
        assert_eq!(r.state(0).selected, None);
        r.key(p.clone(), None, false, false, false);
        assert!(r
            .key(p.clone(), Some(logical), true, false, false)
            .1
            .is_some());
        assert!(r.key(p, Some(logical), false, false, false).0);
    }
}
#[test]
fn bounds_resize_repositions_hits_and_teardown_removes_all_ownership() {
    let mut r = Recipe::default();
    r.open(0);
    for viewport in [VIEWPORT, Size::new(760.0, 560.0), Size::new(1000.0, 800.0)] {
        r.scene(viewport);
        let p = r.panel_rect(0);
        assert!(p.origin.x >= 0.0 && p.origin.y >= 0.0);
        assert!(
            p.origin.x + p.size.width <= viewport.width
                && p.origin.y + p.size.height <= viewport.height
        );
        assert!(p.origin.y < r.trigger_rect(0).unwrap().origin.y);
        assert_eq!(r.regions(0).unwrap().days.len(), 31);
    }
    r.scene(Size::new(759.0, 560.0));
    assert!(!r.is_open(0));
    assert!(r.hits.is_empty());
    r.scene(VIEWPORT);
    r.open(0);
    r.open(1);
    r.set_visible(0, false);
    r.set_visible(1, false);
    assert!(r.router.top_modal().is_none());
    assert!(r.focus.is_none());
    assert!(r.regions(0).is_none() && r.regions(1).is_none());
}

#[test]
fn covered_structural_updates_leave_the_top_owners_press_intact() {
    for update in 0..4 {
        let mut r = Recipe::default();
        r.open(0);
        r.open(1);
        let p = day(&r, 1, date(1, 20));
        r.pointer_move(p);
        r.pointer(true);
        let focus = r.focus;
        match update {
            0 => {
                r.set_visible(0, false);
            }
            1 => {
                r.set_disabled(0, true);
            }
            2 => {
                r.set_range(0, CalendarRange::new(date(2, 1), date(2, 29)).unwrap());
            }
            _ => {
                r.select(0, Some(date(2, 1)));
                r.scene(VIEWPORT);
            }
        }
        assert_eq!(r.focus, focus);
        assert!(r.gesture_owned());
        assert_eq!(
            r.pointer(false).1,
            Some(Change {
                mount: 1,
                value: Some(date(1, 20))
            }),
            "covered update {update}"
        );
    }
}
#[test]
fn undersize_suspends_without_ending_physical_gesture_lifetimes() {
    let mut r = Recipe::default();
    key(&mut r, "Tab", false);
    let enter = RouterKey::Other("Enter".into());
    r.key(enter.clone(), Some("Enter"), true, false, false);
    let p = day(&r, 0, date(1, 20));
    r.pointer_move(p);
    r.pointer(true);
    r.scene(Size::new(700.0, 500.0));
    assert!(!r.is_open(0) && r.hits.is_empty() && r.gesture_owned());
    r.scene(VIEWPORT);
    key(&mut r, "Tab", false);
    assert!(r.key(enter.clone(), Some("Enter"), true, false, false).0);
    assert!(!r.is_open(0));
    assert_eq!(r.pointer(false).1, None);
    assert!(!r.gesture_owned());
    r.key(enter.clone(), Some("Enter"), false, false, false);
    r.key(enter, Some("Enter"), true, false, false);
    assert!(r.is_open(0));
}

#[test]
fn range_and_month_updates_repair_a_newly_disabled_focused_control() {
    let mut r = Recipe::default();
    r.open(0);
    key(&mut r, "ArrowRight", false);
    key(&mut r, "Tab", true);
    assert_eq!(r.focus, Some(r.mounts[0].previous));
    r.set_range(0, CalendarRange::new(date(2, 10), date(2, 20)).unwrap());
    assert!(r.is_open(0));
    assert_eq!(r.router.top_modal(), Some(r.mounts[0].overlay));
    assert_eq!(r.focus, Some(r.mounts[0].day()));
    assert!(r.state(0).focused);
    key(&mut r, "Tab", false);
    assert_eq!(r.focus, Some(r.mounts[0].clear));

    let mut r = Recipe::default();
    r.open(0);
    key(&mut r, "ArrowRight", false);
    key(&mut r, "Tab", false);
    assert_eq!(r.focus, Some(r.mounts[0].next));
    key(&mut r, "Enter", false);
    assert_eq!(r.state(0).active, date(3, 1));
    assert!(r.is_open(0));
    assert_eq!(r.focus, Some(r.mounts[0].day()));
    assert_eq!(r.router.trapped_focus_node(), r.focus);
}
