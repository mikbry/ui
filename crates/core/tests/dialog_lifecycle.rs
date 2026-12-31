//! Public lifecycle/overlay contract tests, not backend or OS focus evidence.
use mikui_core::{geometry::*, prelude::*};
use mikui_runtime::{AppTree, ButtonVariant as TreeButtonVariant, NodeId, NodeKind};

fn n(index: u32) -> NodeId {
    NodeId::from_raw(index, 0)
}
fn panel() -> Rect {
    Rect::new(Point::new(20.0, 20.0), Size::new(200.0, 100.0))
}
fn host() -> DialogOpenReason {
    DialogOpenReason::Programmatic { return_focus: None }
}

fn enabled_button(tree: &AppTree, id: NodeId) -> bool {
    matches!(tree.get(id).map(|node| &node.kind), Some(NodeKind::Button(props)) if !props.disabled)
}

#[test]
fn named_button_disabled_state_is_live_at_open_activation_and_return() {
    let mut tree = AppTree::new();
    let opener = tree
        .push_button_with_disabled(
            tree.root(),
            "Edit profile",
            TreeButtonVariant::Primary,
            "",
            None,
            true,
        )
        .unwrap();
    let save = tree
        .push_button(
            tree.root(),
            "Save profile",
            TreeButtonVariant::Primary,
            "",
            None,
        )
        .unwrap();
    let mut stack = OverlayStack::new();
    let mut dialog = HeadlessDialog::new(n(100));
    assert!(dialog
        .open(
            &mut stack,
            DialogOpenReason::Trigger(opener),
            panel(),
            vec![save],
            |id| enabled_button(&tree, id)
        )
        .is_none());
    let NodeKind::Button(props) = &mut tree.get_mut(opener).unwrap().kind else {
        unreachable!()
    };
    props.disabled = false;
    dialog
        .open(
            &mut stack,
            DialogOpenReason::Trigger(opener),
            panel(),
            vec![save],
            |id| enabled_button(&tree, id),
        )
        .unwrap();
    for id in [opener, save] {
        let NodeKind::Button(props) = &mut tree.get_mut(id).unwrap().kind else {
            unreachable!()
        };
        props.disabled = true;
    }
    assert!(dialog
        .close(&mut stack, DialogCloseRequest::Confirm(save), |id| {
            enabled_button(&tree, id)
        })
        .is_none());
    assert_eq!(
        dialog
            .close(&mut stack, DialogCloseRequest::Escape, |id| enabled_button(
                &tree, id
            ))
            .unwrap()
            .refocus,
        None
    );
}

#[test]
fn actual_named_opener_is_retained_and_reentry_emits_once_per_life() {
    let mut stack = OverlayStack::new();
    let mut dialog = HeadlessDialog::new(n(1));
    for opener in [n(8), n(9)] {
        let reason = DialogOpenReason::Trigger(opener);
        let opened = dialog
            .open(&mut stack, reason, panel(), vec![n(2)], |_| true)
            .unwrap();
        assert_eq!(
            opened,
            DialogOpened {
                reason,
                focus: n(2)
            }
        );
        assert!(dialog
            .open(&mut stack, host(), panel(), vec![], |_| true)
            .is_none());
        assert_eq!(dialog.open_reason(), Some(reason));
        assert_eq!(stack.len(), 1);
        let closed = dialog
            .close(&mut stack, DialogCloseRequest::Confirm(n(2)), |_| true)
            .unwrap();
        assert!(!dialog.is_open());
        assert!(stack.is_empty());
        assert_eq!(closed.reason, DialogCloseReason::Confirm(n(2)));
        assert_eq!(closed.refocus, Some(opener));
        // A host can now apply focus, dispatch its action and reopen. No pending
        // callback/result from the old life is stored inside the model.
        assert!(dialog
            .close(&mut stack, DialogCloseRequest::Confirm(n(2)), |_| true)
            .is_none());
    }
}

#[test]
fn disabled_hidden_inert_and_absent_openers_do_not_block_host_opening() {
    let mut stack = OverlayStack::new();
    let mut dialog = HeadlessDialog::new(n(1));
    // The host's eligibility predicate combines disabled/visibility/inertness
    // and mounted identity checks; the model never guesses those from geometry.
    assert!(dialog
        .open(
            &mut stack,
            DialogOpenReason::Trigger(n(8)),
            panel(),
            vec![],
            |_| false
        )
        .is_none());
    let opened = dialog
        .open(
            &mut stack,
            DialogOpenReason::Programmatic {
                return_focus: Some(n(8)),
            },
            panel(),
            vec![n(2)],
            |_| false,
        )
        .unwrap();
    assert_eq!(opened.focus, n(1));
    assert!(stack.top_owned().is_empty());
    assert_eq!(
        dialog
            .close(&mut stack, DialogCloseRequest::Programmatic, |_| true)
            .unwrap()
            .refocus,
        None
    );
    dialog
        .open(&mut stack, host(), panel(), vec![], |_| true)
        .unwrap();
    assert_eq!(
        dialog
            .close(&mut stack, DialogCloseRequest::Unmount, |_| true)
            .unwrap(),
        DialogClosed {
            reason: DialogCloseReason::Unmount,
            refocus: None
        }
    );
}

#[test]
fn only_explicit_live_owned_controls_can_cancel_confirm_or_close() {
    let mut stack = OverlayStack::new();
    let mut dialog = HeadlessDialog::new(n(1));
    for (request, expected) in [
        (
            DialogCloseRequest::Cancel(n(2)),
            DialogCloseReason::Cancel(n(2)),
        ),
        (
            DialogCloseRequest::Confirm(n(2)),
            DialogCloseReason::Confirm(n(2)),
        ),
        (
            DialogCloseRequest::CloseControl(n(2)),
            DialogCloseReason::CloseControl(n(2)),
        ),
    ] {
        dialog
            .open(&mut stack, host(), panel(), vec![n(2)], |_| true)
            .unwrap();
        assert!(dialog
            .close(&mut stack, DialogCloseRequest::Confirm(n(99)), |_| true)
            .is_none());
        assert!(dialog.close(&mut stack, request, |_| false).is_none());
        assert!(dialog.is_open());
        assert_eq!(
            dialog.close(&mut stack, request, |_| true).unwrap().reason,
            expected
        );
    }
}

#[test]
fn nested_dialogs_reject_covered_openers_and_dismiss_only_the_top() {
    let mut stack = OverlayStack::new();
    let mut lower = HeadlessDialog::new(n(1));
    let mut upper = HeadlessDialog::new(n(3));
    lower
        .open(
            &mut stack,
            DialogOpenReason::Trigger(n(8)),
            panel(),
            vec![n(2)],
            |_| true,
        )
        .unwrap();
    assert!(upper
        .open(
            &mut stack,
            DialogOpenReason::Trigger(n(8)),
            panel(),
            vec![],
            |_| true
        )
        .is_none());
    upper
        .open(
            &mut stack,
            DialogOpenReason::Trigger(n(2)),
            panel(),
            vec![n(4)],
            |_| true,
        )
        .unwrap();
    for request in [
        DialogCloseRequest::Escape,
        DialogCloseRequest::Cancel(n(2)),
        DialogCloseRequest::Confirm(n(2)),
        DialogCloseRequest::OutsidePress {
            point: Point::ZERO,
            hit: None,
        },
    ] {
        assert!(lower.close(&mut stack, request, |_| true).is_none());
    }
    assert_eq!(stack.escape_target(), Some(n(3)));
    assert_eq!(
        upper
            .close(&mut stack, DialogCloseRequest::Escape, |_| true)
            .unwrap()
            .refocus,
        Some(n(2))
    );
    assert!(lower.is_open());
    assert_eq!(stack.len(), 1);
    assert_eq!(
        lower
            .close(&mut stack, DialogCloseRequest::Escape, |_| true)
            .unwrap()
            .refocus,
        Some(n(8))
    );
}

#[test]
fn outside_press_reuses_geometry_and_identity_without_implying_cancel() {
    let mut stack = OverlayStack::new();
    let mut dialog = HeadlessDialog::new(n(1));
    dialog
        .open(&mut stack, host(), panel(), vec![n(2)], |_| true)
        .unwrap();
    assert!(stack.top().unwrap().modal);
    assert!(!stack.focus_loss_dismisses(None));
    for (point, hit) in [(Point::new(30.0, 30.0), None), (Point::ZERO, Some(n(2)))] {
        assert!(dialog
            .close(
                &mut stack,
                DialogCloseRequest::OutsidePress { point, hit },
                |_| true
            )
            .is_none());
    }
    let closed = dialog
        .close(
            &mut stack,
            DialogCloseRequest::OutsidePress {
                point: Point::ZERO,
                hit: Some(n(99)),
            },
            |_| true,
        )
        .unwrap();
    assert_eq!(closed.reason, DialogCloseReason::OutsidePress);
}

#[test]
fn covered_unmount_invalidates_child_return_even_after_refresh() {
    let mut stack = OverlayStack::new();
    let mut parent = HeadlessDialog::new(n(1));
    let mut child = HeadlessDialog::new(n(3));
    parent
        .open(&mut stack, host(), panel(), vec![n(2)], |_| true)
        .unwrap();
    child
        .open(
            &mut stack,
            DialogOpenReason::Trigger(n(2)),
            panel(),
            vec![n(4)],
            |_| true,
        )
        .unwrap();
    assert_eq!(
        parent
            .close(&mut stack, DialogCloseRequest::Unmount, |_| true)
            .unwrap()
            .refocus,
        None
    );
    assert!(child.refresh(&mut stack, panel(), vec![n(4)], |_| true));
    assert_eq!(stack.top().unwrap().trigger, None);
    assert_eq!(
        child
            .close(&mut stack, DialogCloseRequest::Escape, |_| true)
            .unwrap()
            .refocus,
        None
    );
}

#[test]
fn shrinking_parent_ownership_keeps_order_and_invalidates_child_opener() {
    let mut stack = OverlayStack::new();
    let mut parent = HeadlessDialog::new(n(1));
    let mut child = HeadlessDialog::new(n(3));
    parent
        .open(&mut stack, host(), panel(), vec![n(2)], |_| true)
        .unwrap();
    child
        .open(
            &mut stack,
            DialogOpenReason::Trigger(n(2)),
            panel(),
            vec![],
            |_| true,
        )
        .unwrap();
    parent.refresh(&mut stack, panel(), vec![n(5), n(5), n(6)], |id| id != n(6));
    assert_eq!(stack.top_node(), Some(n(3)));
    child.refresh(&mut stack, panel(), vec![], |_| true);
    assert_eq!(
        child
            .close(&mut stack, DialogCloseRequest::Escape, |_| true)
            .unwrap()
            .refocus,
        None
    );
    assert_eq!(stack.top_owned(), &[n(5)]);
}

#[test]
fn restoration_cannot_escape_a_surviving_overlay_or_steal_focus_on_covered_close() {
    let mut stack = OverlayStack::new();
    let mut parent = HeadlessDialog::new(n(1));
    let mut child = HeadlessDialog::new(n(3));
    parent
        .open(
            &mut stack,
            DialogOpenReason::Trigger(n(8)),
            panel(),
            vec![n(2)],
            |_| true,
        )
        .unwrap();
    child
        .open(
            &mut stack,
            DialogOpenReason::Programmatic {
                return_focus: Some(n(8)),
            },
            panel(),
            vec![],
            |_| true,
        )
        .unwrap();
    assert_eq!(
        child
            .close(&mut stack, DialogCloseRequest::Programmatic, |_| true)
            .unwrap()
            .refocus,
        None
    );
    child
        .open(&mut stack, host(), panel(), vec![], |_| true)
        .unwrap();
    assert_eq!(
        parent
            .close(&mut stack, DialogCloseRequest::Programmatic, |_| true)
            .unwrap()
            .refocus,
        None
    );
    assert_eq!(stack.top_node(), Some(n(3)));
}

#[test]
fn removed_and_reallocated_named_targets_are_checked_by_generation() {
    let mut tree = AppTree::new();
    let opener = tree
        .push_button(
            tree.root(),
            "Edit profile",
            TreeButtonVariant::Primary,
            "",
            None,
        )
        .unwrap();
    let control = tree
        .push_button(
            tree.root(),
            "Save profile",
            TreeButtonVariant::Primary,
            "",
            None,
        )
        .unwrap();
    let available = |id| matches!(tree.get(id).map(|n| &n.kind), Some(NodeKind::Button(props)) if !props.disabled);
    let mut stack = OverlayStack::new();
    let mut dialog = HeadlessDialog::new(n(100));
    dialog
        .open(
            &mut stack,
            DialogOpenReason::Trigger(opener),
            panel(),
            vec![control],
            available,
        )
        .unwrap();
    tree.remove_node(opener).unwrap();
    let replacement = tree
        .push_button(
            tree.root(),
            "Other editor",
            TreeButtonVariant::Primary,
            "",
            None,
        )
        .unwrap();
    assert_ne!(opener, replacement);
    let result = dialog
        .close(&mut stack, DialogCloseRequest::Confirm(control), |id| {
            tree.get(id).is_some()
        })
        .unwrap();
    assert_eq!(result.refocus, None);
    assert!(dialog
        .open(
            &mut stack,
            DialogOpenReason::Trigger(opener),
            panel(),
            vec![control],
            |id| tree.get(id).is_some()
        )
        .is_none());
    dialog
        .open(
            &mut stack,
            DialogOpenReason::Trigger(replacement),
            panel(),
            vec![control],
            |id| tree.get(id).is_some(),
        )
        .unwrap();
    tree.remove_node(control).unwrap();
    assert!(dialog
        .close(&mut stack, DialogCloseRequest::Confirm(control), |id| tree
            .get(id)
            .is_some())
        .is_none());
    assert_eq!(
        dialog
            .close(&mut stack, DialogCloseRequest::Escape, |id| tree
                .get(id)
                .is_some())
            .unwrap()
            .refocus,
        Some(replacement)
    );
}

#[test]
fn live_return_eligibility_is_rechecked_and_invalid_bounds_are_atomic() {
    let mut stack = OverlayStack::new();
    let mut dialog = HeadlessDialog::new(n(1));
    assert!(!dialog.refresh(&mut stack, panel(), vec![], |_| true));
    for width in [0.0, -1.0, f32::NAN, f32::INFINITY] {
        let bad = Rect::new(Point::ZERO, Size::new(width, 10.0));
        assert!(dialog
            .open(&mut stack, host(), bad, vec![], |_| true)
            .is_none());
    }
    dialog
        .open(
            &mut stack,
            DialogOpenReason::Trigger(n(8)),
            panel(),
            vec![],
            |_| true,
        )
        .unwrap();
    assert!(!dialog.refresh(
        &mut stack,
        Rect::new(Point::ZERO, Size::ZERO),
        vec![],
        |_| true
    ));
    assert_eq!(stack.top_rect(), Some(panel()));
    assert_eq!(
        dialog
            .close(&mut stack, DialogCloseRequest::Escape, |id| id != n(8))
            .unwrap()
            .refocus,
        None
    );
}
