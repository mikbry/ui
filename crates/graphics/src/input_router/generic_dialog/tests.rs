use mikui_core::{headless::DialogCloseReason, overlay::DismissOn};

use super::*;
use crate::{input_router::RouterKey, CornerRadii, Point, Size};

fn node(index: u32) -> NodeId {
    NodeId::from_raw(index, 0)
}

fn panel() -> Rect {
    Rect::new(Point::new(100.0, 100.0), Size::new(200.0, 200.0))
}

fn hit(index: u32, x: f32, disabled: bool) -> HitTestEntry {
    HitTestEntry {
        node: node(index),
        rect: Rect::new(Point::new(x, 120.0), Size::new(20.0, 20.0)),
        action: None,
        disabled,
        corner_radii: CornerRadii::all(0.0),
        clip_rect: None,
        rounded_clip: None,
        value_rect: None,
        transform: None,
    }
}

fn open(
    router: &mut InputRouter,
    panel_id: u32,
    trigger: u32,
    owned: &[u32],
    hits: &[HitTestEntry],
) -> DialogOpened {
    router
        .open_dialog(
            node(panel_id),
            DialogOpenReason::Trigger(node(trigger)),
            panel(),
            owned.iter().copied().map(node).collect(),
            hits,
        )
        .expect("Dialog opens")
}

fn tab(router: &mut InputRouter, shift: bool, hits: &[HitTestEntry]) {
    router.route_modifiers_changed(shift);
    for pressed in [true, false] {
        assert!(router
            .route_keyboard(RouterKey::Tab, pressed, false, hits)
            .routed
            .is_consumed());
    }
}

#[test]
fn temporarily_covering_a_dialog_cancels_its_held_press() {
    let hits = [hit(1, 0.0, false), hit(2, 160.0, false)];
    let mut router = InputRouter::new();
    open(&mut router, 10, 1, &[2], &hits);
    router.route_cursor_moved(165.0, 125.0);
    assert!(router
        .route_pointer_input(true, &hits, 1.0)
        .routed
        .is_consumed());
    assert_eq!(router.armed(), Some(node(2)));
    router.push_overlay_with_trigger(node(11), panel(), Vec::new(), DismissOn::popover(), node(2));
    assert!(router.armed().is_none());
    router.route_keyboard(RouterKey::Escape, true, false, &hits);
    assert_eq!(router.top_modal(), Some(node(10)));
    let release = router.route_pointer_input(false, &hits, 1.0);
    assert!(release.routed.is_consumed());
    assert!(release.click.is_none());
}

#[test]
fn refreshed_focus_stays_on_the_repaired_control_when_the_old_one_returns() {
    let hits = [
        hit(1, 0.0, false),
        hit(2, 160.0, false),
        hit(3, 210.0, false),
    ];
    let mut router = InputRouter::new();
    open(&mut router, 10, 1, &[2, 3], &hits);
    assert_eq!(router.dialog_focus(&hits), Some(node(2)));
    let disabled_hits = [hits[0].clone(), hit(2, 160.0, true), hits[2].clone()];
    assert!(router.refresh_dialog(node(10), panel(), vec![node(2), node(3)], &disabled_hits));
    assert_eq!(router.dialog_focus(&disabled_hits), Some(node(3)));
    assert!(router.refresh_dialog(node(10), panel(), vec![node(2), node(3)], &hits));
    assert_eq!(router.dialog_focus(&hits), Some(node(3)));
}

#[test]
fn keyboard_entry_wraps_in_declared_order_and_content_activates_without_closing() {
    // Background identity 2 overlaps the modal. Hit order differs from Tab order.
    let hits = [
        hit(1, 0.0, false),
        hit(4, 230.0, false),
        hit(3, 170.0, false),
        hit(5, 200.0, true),
        hit(2, 170.0, false),
    ];
    let mut router = InputRouter::new();
    assert_eq!(
        open(&mut router, 10, 1, &[5, 3, 4, 3], &hits).focus,
        node(3)
    );
    assert_eq!(router.dialog_focus(&hits), Some(node(3)));
    tab(&mut router, true, &hits);
    assert_eq!(router.dialog_focus(&hits), Some(node(4)));
    tab(&mut router, false, &hits);
    assert_eq!(router.dialog_focus(&hits), Some(node(3)));
    tab(&mut router, false, &hits);
    assert_eq!(router.dialog_focus(&hits), Some(node(4)));

    router.route_cursor_moved(175.0, 125.0);
    assert!(router
        .route_pointer_input(true, &hits, 1.0)
        .routed
        .is_consumed());
    assert_eq!(
        router
            .route_pointer_input(false, &hits, 1.0)
            .click
            .unwrap()
            .node,
        node(3)
    );
    router.notify_focus_moved(Some(node(3)));
    assert_eq!(router.dialog_focus(&hits), Some(node(3)));
    assert!(router
        .route_keyboard(
            super::super::router_key_from_dom_code("Enter"),
            true,
            false,
            &hits
        )
        .routed
        .is_consumed());
    assert_eq!(router.top_modal(), Some(node(10)));
    assert!(router.take_dialog_dismissed().is_none());

    let life = router.dialog_generation(node(10)).unwrap();
    assert!(router
        .close_dialog(&life, WgpuDialogCloseRequest::Confirm(node(5)), &hits)
        .is_none());
    assert!(router
        .close_dialog(&life, WgpuDialogCloseRequest::Confirm(node(2)), &hits)
        .is_none());
    let closed = router
        .close_dialog(&life, WgpuDialogCloseRequest::Confirm(node(4)), &hits)
        .unwrap();
    assert_eq!(closed.reason, DialogCloseReason::Confirm(node(4)));
    assert_eq!(closed.refocus, Some(node(1)));
    assert!(router
        .close_dialog(&life, WgpuDialogCloseRequest::Cancel(node(3)), &hits)
        .is_none());
}

#[test]
fn escape_targets_one_dialog_and_owns_repeat_and_release_across_reentry() {
    let hits = [
        hit(1, 0.0, false),
        hit(2, 160.0, false),
        hit(3, 210.0, false),
    ];
    let mut router = InputRouter::new();
    open(&mut router, 10, 1, &[2], &hits);
    open(&mut router, 11, 2, &[3], &hits);
    assert!(router
        .route_keyboard(RouterKey::Escape, true, false, &hits)
        .routed
        .is_consumed());
    assert_eq!(
        router.take_dialog_dismissed(),
        Some((
            node(11),
            DialogClosed {
                reason: DialogCloseReason::Escape,
                refocus: Some(node(2)),
            }
        ))
    );
    assert!(router.take_dialog_dismissed().is_none());
    assert_eq!(router.dialog_focus(&hits), Some(node(2)));
    open(&mut router, 11, 2, &[3], &hits);
    for (down, repeat) in [(true, true), (false, false), (true, true)] {
        assert!(router
            .route_keyboard(RouterKey::Escape, down, repeat, &hits)
            .routed
            .is_consumed());
        assert_eq!(router.top_modal(), Some(node(11)));
        assert!(router.take_dialog_dismissed().is_none());
    }
}

#[test]
fn backdrop_dismisses_only_its_event_start_dialog_and_never_activates_underneath() {
    let hits = [
        hit(1, 0.0, false),
        hit(2, 160.0, false),
        hit(3, 210.0, false),
    ];
    let mut router = InputRouter::new();
    open(&mut router, 10, 1, &[2], &hits);
    open(&mut router, 11, 2, &[3], &hits);
    for pressed in [true, false] {
        let routed = router.route_pointer_input(pressed, &hits, 1.0);
        assert!(routed.routed.is_consumed() && routed.click.is_none());
    }
    assert!(!router.gesture_owned());
    router.route_cursor_moved(165.0, 125.0);
    assert!(router
        .route_pointer_input(true, &hits, 1.0)
        .routed
        .is_consumed());
    assert!(
        router.armed().is_none(),
        "covered control cannot arm through blank chrome"
    );
    assert_eq!(router.top_modal(), Some(node(11)));
    assert!(router
        .route_pointer_input(false, &hits, 1.0)
        .click
        .is_none());

    router.route_cursor_moved(5.0, 125.0);
    assert!(router
        .route_pointer_input(true, &hits, 1.0)
        .routed
        .is_consumed());
    assert_eq!(
        router.take_dialog_dismissed(),
        Some((
            node(11),
            DialogClosed {
                reason: DialogCloseReason::OutsidePress,
                refocus: Some(node(2)),
            }
        ))
    );
    assert_eq!(router.top_modal(), Some(node(10)));
    let release = router.route_pointer_input(false, &hits, 1.0);
    assert!(release.routed.is_consumed() && release.click.is_none());
}

#[test]
fn foreign_overlay_owns_the_event_and_covered_unmount_preserves_focus() {
    let hits = [
        hit(1, 0.0, false),
        hit(2, 160.0, false),
        hit(3, 210.0, false),
        hit(4, 250.0, false),
    ];
    let mut router = InputRouter::new();
    open(&mut router, 10, 1, &[2], &hits);
    open(&mut router, 11, 2, &[3], &hits);
    router.push_overlay_with_trigger(
        node(12),
        panel(),
        vec![node(4)],
        DismissOn::popover(),
        node(3),
    );
    router.route_cursor_moved(5.0, 125.0);
    router.route_pointer_input(true, &hits, 1.0);
    assert_eq!(router.take_dismissed_for(node(12)), Some(Some(node(3))));
    assert!(router.take_dialog_dismissed().is_none());
    assert_eq!(router.dialog_focus(&hits), Some(node(3)));
    let parent = router.dialog_generation(node(10)).unwrap();
    assert!(router
        .close_dialog(&parent, WgpuDialogCloseRequest::Cancel(node(2)), &hits)
        .is_none());
    assert_eq!(
        router
            .close_dialog(&parent, WgpuDialogCloseRequest::Unmount, &hits)
            .unwrap()
            .refocus,
        None
    );
    assert_eq!(router.dialog_focus(&hits), Some(node(3)));
    assert!(router.refresh_dialog(node(11), panel(), vec![node(3)], &hits));
    let child = router.dialog_generation(node(11)).unwrap();
    assert_eq!(
        router
            .close_dialog(&child, WgpuDialogCloseRequest::CloseControl(node(3)), &hits)
            .unwrap(),
        DialogClosed {
            reason: DialogCloseReason::CloseControl(node(3)),
            refocus: None
        }
    );
}

#[test]
fn refresh_cancels_stale_arms_and_repairs_focus_to_live_controls_or_panel() {
    let mut hits = [
        hit(1, 0.0, false),
        hit(2, 160.0, false),
        hit(3, 210.0, false),
    ];
    let mut router = InputRouter::new();
    open(&mut router, 10, 1, &[2, 3], &hits);
    router.route_cursor_moved(165.0, 125.0);
    router.route_pointer_input(true, &hits, 1.0);
    assert_eq!(router.armed(), Some(node(2)));
    hits[1].disabled = true;
    assert!(router.refresh_dialog(node(10), panel(), vec![node(2), node(3)], &hits));
    assert_eq!(router.dialog_focus(&hits), Some(node(3)));
    assert!(router.armed().is_none());
    assert!(router
        .route_pointer_input(false, &hits, 1.0)
        .click
        .is_none());
    assert!(router.refresh_dialog(node(10), panel(), vec![], &hits));
    assert_eq!(router.dialog_focus(&hits), Some(node(10)));
    tab(&mut router, false, &hits);
    tab(&mut router, true, &hits);
    router.route_focus_lost();
    assert_eq!(router.dialog_focus(&hits), Some(node(10)));
}

#[test]
fn exact_restore_identity_and_life_tokens_survive_reopen_safely() {
    let mut hits = [hit(1, 0.0, false), hit(2, 160.0, false)];
    let mut router = InputRouter::new();
    assert!(router
        .open_dialog(
            node(10),
            DialogOpenReason::Trigger(node(1)),
            Rect::new(Point::new(0.0, 0.0), Size::new(0.0, 20.0)),
            vec![node(2)],
            &hits
        )
        .is_none());
    open(&mut router, 10, 1, &[2], &hits);
    let old = router.dialog_generation(node(10)).unwrap();
    hits[0].node = NodeId::from_raw(1, 1);
    let result = router
        .close_dialog(&old, WgpuDialogCloseRequest::Cancel(node(2)), &hits)
        .unwrap();
    assert_eq!(
        result,
        DialogClosed {
            reason: DialogCloseReason::Cancel(node(2)),
            refocus: None
        }
    );
    let reason = DialogOpenReason::Programmatic {
        return_focus: Some(hits[0].node),
    };
    assert!(router
        .open_dialog(node(10), reason, panel(), vec![], &hits)
        .is_some());
    assert!(router
        .open_dialog(node(10), reason, panel(), vec![node(2)], &hits)
        .is_none());
    assert!(router
        .close_dialog(&old, WgpuDialogCloseRequest::Programmatic, &hits)
        .is_none());
    let current = router.dialog_generation(node(10)).unwrap();
    let closed = router
        .close_dialog(&current, WgpuDialogCloseRequest::Programmatic, &hits)
        .unwrap();
    assert_eq!(closed.refocus, Some(hits[0].node));
    assert!(router.top_modal().is_none());

    hits[0].disabled = true;
    router
        .open_dialog(node(10), reason, panel(), vec![], &hits)
        .unwrap();
    hits[0].disabled = false;
    assert!(router.refresh_dialog(node(10), panel(), vec![], &hits));
    let current = router.dialog_generation(node(10)).unwrap();
    let closed = router
        .close_dialog(&current, WgpuDialogCloseRequest::Programmatic, &hits)
        .unwrap();
    assert_eq!(
        closed.refocus, None,
        "refresh cannot create a return target"
    );
}
