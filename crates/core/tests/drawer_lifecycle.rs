//! Public headless composition tests. Keyboard activations and drag releases
//! are host-normalized requests, not browser/native/terminal input evidence.
use mikui_core::{geometry::*, input::Key, prelude::*};
use mikui_runtime::{AppTree, ButtonVariant as TreeButtonVariant, NodeId, NodeKind};

fn n(index: u32) -> NodeId {
    NodeId::from_raw(index, 0)
}
fn viewport() -> Rect {
    Rect::new(Point::new(10.0, 20.0), Size::new(600.0, 400.0))
}
fn host() -> DialogOpenReason {
    DialogOpenReason::Programmatic { return_focus: None }
}
fn drag(distance: f32, duration_ms: f32) -> DrawerDrag {
    DrawerDrag {
        outward_distance: distance,
        duration_ms,
    }
}
fn open(drawer: &mut HeadlessDrawer, stack: &mut OverlayStack) {
    drawer
        .open(
            stack,
            DialogOpenReason::Trigger(n(8)),
            viewport(),
            vec![n(2)],
            |_| true,
        )
        .unwrap();
}

#[test]
fn four_edges_reuse_sheet_geometry_and_modal_entry_policy() {
    assert_eq!(
        HeadlessDrawer::new(n(1)).panel_rect(viewport()),
        Some(Rect::new(Point::new(10.0, 100.0), Size::new(600.0, 320.0)))
    );
    for (side, expected) in [
        (
            Side::Top,
            Rect::new(Point::new(10.0, 20.0), Size::new(600.0, 100.0)),
        ),
        (
            Side::Bottom,
            Rect::new(Point::new(10.0, 320.0), Size::new(600.0, 100.0)),
        ),
        (
            Side::Left,
            Rect::new(Point::new(10.0, 20.0), Size::new(100.0, 400.0)),
        ),
        (
            Side::Right,
            Rect::new(Point::new(510.0, 20.0), Size::new(100.0, 400.0)),
        ),
    ] {
        let mut drawer = HeadlessDrawer::new(n(1)).side(side).extent(100.0);
        let mut stack = OverlayStack::new();
        open(&mut drawer, &mut stack);
        let entry = stack.top().unwrap();
        assert_eq!(entry.rect, expected);
        assert_eq!(entry.dismiss, DismissOn::modal());
        assert!(entry.modal);
        assert_eq!(entry.trigger, Some(n(8)));
        assert_eq!(entry.owned, [n(2)]);
        assert_eq!(stack.escape_target(), Some(n(1)));
        assert!(!stack.focus_loss_dismisses(None));
        assert_eq!(
            HeadlessDrawer::new(n(1))
                .side(side)
                .extent(900.0)
                .panel_rect(viewport()),
            Some(viewport())
        );
    }
}

#[test]
fn normalized_keyboard_button_activation_retains_actual_opener_and_emits_once() {
    let mut drawer = HeadlessDrawer::new(n(1));
    let mut stack = OverlayStack::new();
    for (key, opener) in [
        (Key::Enter, n(8)),
        (Key::Space, n(9)),
        (Key::Char(' '), n(8)),
    ] {
        // Native button activation has already resolved fresh Enter/Space to
        // this explicit control. There is no global Enter-to-close/confirm.
        assert!(key.is_activation());
        let reason = DialogOpenReason::Trigger(opener);
        assert_eq!(
            drawer.open(&mut stack, reason, viewport(), vec![n(2)], |_| true),
            Some(DialogOpened {
                reason,
                focus: n(2)
            })
        );
        assert!(drawer
            .open(&mut stack, host(), viewport(), vec![], |_| true)
            .is_none());
        assert_eq!(drawer.open_reason(), Some(reason));
        assert_eq!(stack.len(), 1);
        // The host designates a Close button; unrelated content cannot close.
        assert!(drawer
            .close(&mut stack, DialogCloseRequest::CloseControl(n(99)), |_| {
                true
            })
            .is_none());
        let request = DialogCloseRequest::CloseControl(n(2));
        assert_eq!(
            drawer.close(&mut stack, request, |_| true),
            Some(DialogClosed {
                reason: DialogCloseReason::CloseControl(n(2)),
                refocus: Some(opener)
            })
        );
        assert!(!drawer.is_open());
        assert!(stack.is_empty());
        assert!(drawer.close(&mut stack, request, |_| true).is_none());
        assert!(drawer
            .settle_drag(&mut stack, n(1), drag(100.0, 10.0), |_| true)
            .is_none());
    }
}

fn button(tree: &mut AppTree, label: &str, disabled: bool) -> NodeId {
    tree.push_button_with_disabled(
        tree.root(),
        label,
        TreeButtonVariant::Primary,
        "",
        None,
        disabled,
    )
    .unwrap()
}
fn enabled(tree: &AppTree, id: NodeId) -> bool {
    matches!(tree.get(id).map(|node| &node.kind), Some(NodeKind::Button(props)) if !props.disabled)
}
fn disable(tree: &mut AppTree, id: NodeId, disabled: bool) {
    let NodeKind::Button(props) = &mut tree.get_mut(id).unwrap().kind else {
        unreachable!()
    };
    props.disabled = disabled;
}

#[test]
fn disabled_and_reallocated_named_controls_are_live_for_open_close_drag_and_return() {
    let mut tree = AppTree::new();
    let opener = button(&mut tree, "Open settings", true);
    let close = button(&mut tree, "Close settings", false);
    let mut drawer = HeadlessDrawer::new(n(1000));
    let mut stack = OverlayStack::new();
    assert!(drawer
        .open(
            &mut stack,
            DialogOpenReason::Trigger(opener),
            viewport(),
            vec![close],
            |id| enabled(&tree, id)
        )
        .is_none());
    // Host opening still works when the trigger is disabled or absent.
    drawer
        .open(&mut stack, host(), viewport(), vec![close], |id| {
            enabled(&tree, id)
        })
        .unwrap();
    disable(&mut tree, close, true);
    assert!(drawer
        .close(&mut stack, DialogCloseRequest::CloseControl(close), |id| {
            enabled(&tree, id)
        })
        .is_none());
    assert!(drawer
        .settle_drag(&mut stack, close, drag(100.0, 1.0), |id| enabled(&tree, id))
        .is_none());
    assert_eq!(
        drawer
            .close(&mut stack, DialogCloseRequest::Escape, |id| enabled(
                &tree, id
            ))
            .unwrap()
            .refocus,
        None
    );

    disable(&mut tree, opener, false);
    disable(&mut tree, close, false);
    drawer
        .open(
            &mut stack,
            DialogOpenReason::Trigger(opener),
            viewport(),
            vec![close],
            |id| enabled(&tree, id),
        )
        .unwrap();
    tree.remove_node(close).unwrap();
    let replacement = button(&mut tree, "Replacement close", false);
    assert_ne!(replacement, close);
    assert!(drawer
        .settle_drag(&mut stack, close, drag(100.0, 1.0), |id| enabled(&tree, id))
        .is_none());
    assert!(drawer
        .settle_drag(&mut stack, replacement, drag(100.0, 1.0), |id| enabled(
            &tree, id
        ))
        .is_none());
    drawer.refresh(&mut stack, viewport(), vec![replacement], |id| {
        enabled(&tree, id)
    });
    disable(&mut tree, opener, true);
    assert_eq!(
        drawer.settle_drag(&mut stack, replacement, drag(100.0, 1.0), |id| enabled(
            &tree, id
        )),
        Some(DrawerDragSettled::Closed { refocus: None })
    );

    disable(&mut tree, opener, false);
    drawer
        .open(
            &mut stack,
            DialogOpenReason::Trigger(opener),
            viewport(),
            vec![replacement],
            |id| enabled(&tree, id),
        )
        .unwrap();
    tree.remove_node(opener).unwrap();
    let new_opener = button(&mut tree, "Other opener", false);
    assert_ne!(new_opener, opener);
    assert_eq!(
        drawer
            .close(&mut stack, DialogCloseRequest::Escape, |id| enabled(
                &tree, id
            ))
            .unwrap()
            .refocus,
        None
    );
    assert!(drawer
        .open(
            &mut stack,
            DialogOpenReason::Trigger(opener),
            viewport(),
            vec![],
            |id| enabled(&tree, id)
        )
        .is_none());
}

#[test]
fn release_thresholds_use_visible_extent_on_every_axis() {
    for side in [Side::Top, Side::Bottom, Side::Left, Side::Right] {
        // Requested extent exceeds the viewport: use 400 vertical/600
        // horizontal, not the configured 900 or the cross-axis dimension.
        let extent = if matches!(side, Side::Top | Side::Bottom) {
            400.0
        } else {
            600.0
        };
        for (distance, expected_close) in [
            (extent * 0.25 - 0.01, false),
            (extent * 0.25, true),
            (extent * 0.25 + 0.01, true),
        ] {
            let mut drawer = HeadlessDrawer::new(n(1)).side(side).extent(900.0);
            let mut stack = OverlayStack::new();
            open(&mut drawer, &mut stack);
            let result = drawer.settle_drag(&mut stack, n(1), drag(distance, 10_000.0), |_| true);
            assert_eq!(
                result,
                Some(if expected_close {
                    DrawerDragSettled::Closed {
                        refocus: Some(n(8)),
                    }
                } else {
                    DrawerDragSettled::Open
                })
            );
            assert_eq!(drawer.is_open(), !expected_close);
            assert_eq!(stack.len(), usize::from(!expected_close));
        }
    }
}

#[test]
fn release_speed_boundary_inward_zero_and_nonfinite_samples() {
    for (distance, time, closes) in [
        (3.99, 10.0, false),
        (4.0, 10.0, false),
        (4.01, 10.0, true),
        (-1000.0, 1.0, false),
        (0.0, 0.001, false),
        (f32::MAX, f32::MIN_POSITIVE, true),
    ] {
        let mut drawer = HeadlessDrawer::new(n(1));
        let mut stack = OverlayStack::new();
        open(&mut drawer, &mut stack);
        assert_eq!(
            drawer.settle_drag(&mut stack, n(2), drag(distance, time), |_| true),
            Some(if closes {
                DrawerDragSettled::Closed {
                    refocus: Some(n(8)),
                }
            } else {
                DrawerDragSettled::Open
            })
        );
    }
    let mut drawer = HeadlessDrawer::new(n(1));
    let mut stack = OverlayStack::new();
    open(&mut drawer, &mut stack);
    for sample in [
        drag(f32::NAN, 1.0),
        drag(f32::INFINITY, 1.0),
        drag(f32::NEG_INFINITY, 1.0),
        drag(100.0, 0.0),
        drag(100.0, -1.0),
        drag(100.0, f32::NAN),
        drag(100.0, f32::INFINITY),
    ] {
        assert!(drawer
            .settle_drag(&mut stack, n(1), sample, |_| true)
            .is_none());
        assert!(drawer.is_open());
        assert_eq!(stack.len(), 1);
        assert_eq!(stack.top().unwrap().trigger, Some(n(8)));
    }
}

#[test]
fn drag_rejects_foreign_or_ineligible_sources_without_mutation() {
    let mut drawer = HeadlessDrawer::new(n(1));
    let mut stack = OverlayStack::new();
    open(&mut drawer, &mut stack);
    for source in [n(8), n(99), NodeId::from_raw(2, 1)] {
        assert!(drawer
            .settle_drag(&mut stack, source, drag(100.0, 1.0), |_| true)
            .is_none());
    }
    for source in [n(1), n(2)] {
        assert!(drawer
            .settle_drag(&mut stack, source, drag(100.0, 1.0), |_| false)
            .is_none());
    }
    assert!(drawer.is_open());
    assert_eq!(stack.len(), 1);
    assert_eq!(
        drawer.settle_drag(&mut stack, n(1), drag(100.0, 1.0), |id| id != n(8)),
        Some(DrawerDragSettled::Closed { refocus: None })
    );
    // A committed close can reopen synchronously; no pending settle is stored.
    open(&mut drawer, &mut stack);
    assert_eq!(
        drawer.settle_drag(&mut stack, n(2), drag(1.0, 100.0), |_| true),
        Some(DrawerDragSettled::Open)
    );
    assert!(drawer.is_open());
}

#[test]
fn drawer_and_dialog_share_topmost_gates_and_covered_unmount_invalidation() {
    let mut drawer = HeadlessDrawer::new(n(1));
    let mut dialog = HeadlessDialog::new(n(3));
    let mut stack = OverlayStack::new();
    open(&mut drawer, &mut stack);
    dialog
        .open(
            &mut stack,
            DialogOpenReason::Trigger(n(2)),
            viewport(),
            vec![n(4)],
            |_| true,
        )
        .unwrap();
    let mut other = HeadlessDrawer::new(n(5));
    assert!(other
        .open(
            &mut stack,
            DialogOpenReason::Trigger(n(2)),
            viewport(),
            vec![],
            |_| true
        )
        .is_none());
    for request in [
        DialogCloseRequest::Escape,
        DialogCloseRequest::CloseControl(n(2)),
        DialogCloseRequest::OutsidePress {
            point: Point::ZERO,
            hit: None,
        },
    ] {
        assert!(drawer.close(&mut stack, request, |_| true).is_none());
    }
    for source in [n(1), n(2), n(3), n(4)] {
        assert!(drawer
            .settle_drag(&mut stack, source, drag(100.0, 1.0), |_| true)
            .is_none());
    }
    assert!(drawer.refresh(&mut stack, viewport(), vec![n(2)], |_| true));
    assert_eq!(stack.top_node(), Some(n(3)));
    assert_eq!(
        drawer
            .close(&mut stack, DialogCloseRequest::Unmount, |_| true)
            .unwrap()
            .refocus,
        None
    );
    dialog.refresh(&mut stack, viewport(), vec![n(4)], |_| true);
    assert_eq!(stack.top().unwrap().trigger, None);
    assert_eq!(
        dialog
            .close(&mut stack, DialogCloseRequest::Escape, |_| true)
            .unwrap()
            .refocus,
        None
    );
    assert!(stack.is_empty());
}

#[test]
fn two_drawers_with_the_same_opener_still_require_the_exact_top_identity() {
    let mut lower = HeadlessDrawer::new(n(1));
    let mut upper = HeadlessDrawer::new(n(3));
    let mut stack = OverlayStack::new();
    open(&mut lower, &mut stack);
    upper
        .open(
            &mut stack,
            DialogOpenReason::Programmatic {
                return_focus: Some(n(8)),
            },
            viewport(),
            vec![n(4)],
            |_| true,
        )
        .unwrap();
    // Even the upper panel/owned IDs cannot authorize the lower owner.
    for source in [n(3), n(4)] {
        assert!(lower
            .settle_drag(&mut stack, source, drag(100.0, 1.0), |_| true)
            .is_none());
    }
    // The shared restoration rule rejects a live background anchor while the
    // lower modal survives; it does not invent a default destination.
    assert_eq!(
        upper.settle_drag(&mut stack, n(3), drag(100.0, 1.0), |_| true),
        Some(DrawerDragSettled::Closed { refocus: None })
    );
    assert_eq!(stack.top_node(), Some(n(1)));
    assert!(lower.is_open());
    assert_eq!(
        lower
            .close(&mut stack, DialogCloseRequest::Escape, |_| true)
            .unwrap()
            .refocus,
        Some(n(8))
    );
}

#[test]
fn sheet_parent_removal_and_refresh_cannot_resurrect_a_drawer_anchor() {
    for remove in [false, true] {
        let mut stack = OverlayStack::new();
        let sheet = HeadlessSheet::new();
        stack.push(
            sheet
                .entry(n(10), Some(n(8)), viewport(), vec![n(11)])
                .unwrap(),
        );
        let mut drawer = HeadlessDrawer::new(n(1));
        drawer
            .open(
                &mut stack,
                DialogOpenReason::Trigger(n(11)),
                viewport(),
                vec![n(2)],
                |_| true,
            )
            .unwrap();
        if remove {
            stack.remove(n(10));
        } else {
            stack.push(sheet.entry(n(10), Some(n(8)), viewport(), vec![]).unwrap());
        }
        drawer.refresh(&mut stack, viewport(), vec![n(2)], |_| true);
        assert_eq!(stack.top().unwrap().trigger, None);
        assert_eq!(
            drawer.settle_drag(&mut stack, n(2), drag(100.0, 1.0), |_| true),
            Some(DrawerDragSettled::Closed { refocus: None })
        );
        assert_eq!(stack.top_node(), if remove { None } else { Some(n(10)) });
    }
}

#[test]
fn refresh_preserves_focus_order_filters_ownership_and_updates_release_extent() {
    let mut drawer = HeadlessDrawer::new(n(1)).extent(900.0);
    let mut stack = OverlayStack::new();
    let opened = drawer
        .open(
            &mut stack,
            host(),
            viewport(),
            vec![n(2), n(2), n(3)],
            |id| id != n(3),
        )
        .unwrap();
    assert_eq!(opened.focus, n(2));
    assert_eq!(stack.top_owned(), &[n(2)]);
    let small = Rect::new(Point::new(40.0, 50.0), Size::new(300.0, 100.0));
    assert!(drawer.refresh(&mut stack, small, vec![n(4), n(4), n(2)], |id| id != n(2)));
    assert_eq!(stack.top_owned(), &[n(4)]);
    assert_eq!(stack.top_rect(), Some(small));
    assert_eq!(drawer.open_reason(), Some(host()));
    assert!(drawer
        .settle_drag(&mut stack, n(2), drag(25.0, 1000.0), |_| true)
        .is_none());
    assert_eq!(
        drawer.settle_drag(&mut stack, n(4), drag(25.0, 1000.0), |_| true),
        Some(DrawerDragSettled::Closed { refocus: None })
    );
    let opened = drawer
        .open(&mut stack, host(), small, vec![n(2)], |_| false)
        .unwrap();
    assert_eq!(opened.focus, n(1));
    assert!(stack.top_owned().is_empty());
    assert_eq!(
        drawer.settle_drag(&mut stack, n(1), drag(25.0, 1000.0), |_| true),
        Some(DrawerDragSettled::Closed { refocus: None })
    );
}

#[test]
fn outside_press_uses_refreshed_panel_and_identity_without_content_activation() {
    let mut stack = OverlayStack::new();
    let mut drawer = HeadlessDrawer::new(n(1)).extent(100.0);
    open(&mut drawer, &mut stack);
    for (point, hit) in [(Point::new(20.0, 330.0), None), (Point::ZERO, Some(n(2)))] {
        assert!(drawer
            .close(
                &mut stack,
                DialogCloseRequest::OutsidePress { point, hit },
                |_| true
            )
            .is_none());
    }
    let resized = Rect::new(Point::new(100.0, 100.0), Size::new(800.0, 800.0));
    assert!(drawer.refresh(&mut stack, resized, vec![n(2)], |_| true));
    assert!(drawer
        .close(
            &mut stack,
            DialogCloseRequest::OutsidePress {
                point: Point::new(110.0, 810.0),
                hit: None
            },
            |_| true
        )
        .is_none());
    assert_eq!(
        drawer.close(
            &mut stack,
            DialogCloseRequest::OutsidePress {
                point: Point::new(20.0, 330.0), // old interior is now outside
                hit: None
            },
            |_| true
        ),
        Some(DialogClosed {
            reason: DialogCloseReason::OutsidePress,
            refocus: Some(n(8))
        })
    );
    assert!(stack.is_empty());
}

#[test]
fn invalid_geometry_is_atomic_and_invalid_extents_retain_sheet_configuration() {
    let mut drawer = HeadlessDrawer::new(n(1));
    let mut stack = OverlayStack::new();
    assert!(!drawer.refresh(&mut stack, viewport(), vec![], |_| true));
    let bad = [
        Rect::new(Point::ZERO, Size::ZERO),
        Rect::new(Point::ZERO, Size::new(-1.0, 10.0)),
        Rect::new(Point::new(f32::NAN, 0.0), Size::new(10.0, 10.0)),
        Rect::new(Point::ZERO, Size::new(10.0, f32::INFINITY)),
        Rect::new(Point::new(f32::MAX, 0.0), Size::new(f32::MAX, 10.0)),
    ];
    for rect in bad {
        assert!(drawer
            .open(&mut stack, host(), rect, vec![], |_| true)
            .is_none());
        assert!(!drawer.is_open());
        assert!(stack.is_empty());
    }
    open(&mut drawer, &mut stack);
    let prior = stack.top_rect();
    for rect in bad {
        assert!(!drawer.refresh(&mut stack, rect, vec![n(99)], |_| true));
        assert_eq!(stack.top_rect(), prior);
        assert_eq!(stack.top_owned(), &[n(2)]);
    }
    for extent in [0.0, -1.0, f32::NAN, f32::INFINITY] {
        assert_eq!(
            HeadlessDrawer::new(n(1))
                .extent(100.0)
                .extent(extent)
                .panel_rect(viewport()),
            Some(Rect::new(Point::new(10.0, 320.0), Size::new(600.0, 100.0)))
        );
    }
    assert!(drawer
        .close(&mut stack, DialogCloseRequest::Unmount, |_| true)
        .is_some());
    assert!(stack.is_empty());
}

#[test]
fn top_revision_invalidates_gestures_after_transient_coverage() {
    let mut stack = OverlayStack::new();
    let mut drawer = HeadlessDrawer::new(n(1));
    open(&mut drawer, &mut stack);
    let initial = stack.top_revision();
    assert!(drawer.refresh(&mut stack, viewport(), vec![n(2)], |_| true));
    assert_eq!(stack.top_revision(), initial);

    let mut covering = HeadlessDrawer::new(n(3));
    covering
        .open(&mut stack, host(), viewport(), vec![], |_| true)
        .unwrap();
    assert_ne!(stack.top_revision(), initial);
    let covered = stack.top_revision();
    covering
        .close(&mut stack, DialogCloseRequest::Programmatic, |_| true)
        .unwrap();
    assert_ne!(stack.top_revision(), covered);
    assert_eq!(stack.top_node(), Some(n(1)));

    let mut covering = HeadlessDrawer::new(n(4));
    covering
        .open(&mut stack, host(), viewport(), vec![], |_| true)
        .unwrap();
    let covered = stack.top_revision();
    drawer
        .close(&mut stack, DialogCloseRequest::Unmount, |_| true)
        .unwrap();
    assert_eq!(stack.top_revision(), covered);
    assert_eq!(stack.pop().unwrap().node, n(4));
    assert_ne!(stack.top_revision(), covered);
}
