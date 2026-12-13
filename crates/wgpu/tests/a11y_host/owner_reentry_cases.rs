//! Bounded synchronous native observer reentry at the notification boundary.
use super::cases::{child_ids, inert, object_for};
use super::notifications::post_with;
use super::observer::Observer;
use super::*;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Mode {
    Read,
    Press,
    PressRepublish,
    Failure,
    Focus,
    RepublishSame,
    Rename,
    Move,
    MissedMove,
    Remove,
    ReplaceTree,
    Disable,
    CloseLayout,
    CloseFocus,
}

/// Copy the expected frame first, then query actual AppKit with no pilot borrow.
fn consistent(owner: &Rc<RefCell<Owner>>, pilot: &Rc<RefCell<Pilot<'_>>>) {
    let (items, view, focus, shared) = {
        let pilot = pilot
            .try_borrow_mut()
            .expect("adapter borrowed across post");
        (
            pilot
                .last
                .iter()
                .map(|item| (item.clone(), pilot.objects[&item.node.id].0))
                .collect::<Vec<_>>(),
            pilot.host.view.0,
            pilot.focus,
            pilot.shared.clone(),
        )
    };
    {
        let owner = owner.try_borrow_mut().expect("owner borrowed across post");
        let _tree = owner
            .tree
            .try_borrow_mut()
            .expect("tree borrowed across post");
        let mailbox = shared.try_lock().expect("mailbox locked across post");
        assert_eq!(mailbox.snapshot.as_ref().unwrap().focus, focus);
    }
    REGISTRY.with(|r| assert!(r.try_borrow_mut().is_ok()));
    let object = |id| {
        items
            .iter()
            .find(|(item, _)| item.node.id == id)
            .map_or(view, |(_, object)| *object)
    };
    unsafe {
        assert_eq!(
            child_ids(view),
            items
                .iter()
                .filter(|(i, _)| i.node.parent == Some(NativeNodeId::WINDOW))
                .map(|(_, object)| *object)
                .collect::<Vec<_>>()
        );
        for (item, target) in &items {
            assert_eq!(frame(*target), item.screen);
            assert_eq!(
                send0::<Id>(*target, c"accessibilityParent"),
                object(item.node.parent.unwrap())
            );
            assert_eq!(
                child_ids(*target),
                item.node
                    .children
                    .iter()
                    .map(|id| object(*id))
                    .collect::<Vec<_>>()
            );
            assert_eq!(text(*target, c"accessibilityLabel"), item.node.name);
            assert_eq!(
                send0::<Bool>(*target, c"isAccessibilityFocused"),
                boolean(item.node.id == focus)
            );
        }
    }
}

pub(super) fn exercise(main: &Main) {
    let created = CREATED.load(Ordering::SeqCst);
    let destroyed = DESTROYED.load(Ordering::SeqCst);
    let modes = [
        Mode::Read,
        Mode::Press,
        Mode::PressRepublish,
        Mode::Failure,
        Mode::Focus,
        Mode::RepublishSame,
        Mode::Rename,
        Mode::Move,
        Mode::MissedMove,
        Mode::Remove,
        Mode::ReplaceTree,
        Mode::Disable,
        Mode::CloseLayout,
        Mode::CloseFocus,
    ];
    for mode in modes {
        let _pool = Pool::new(main);
        let count = Rc::new(Cell::new(0));
        let owner = Rc::new(RefCell::new(Owner::new(9605, count.clone())));
        let source = owner.borrow().source;
        let shared = owner.borrow().shared.clone();
        let pilot = Rc::new(RefCell::new(Pilot::new(main, shared.clone())));
        pilot.borrow_mut().enable(true);
        let plan = pilot.borrow_mut().publish(&owner).unwrap();
        let button = object_for(&pilot.borrow(), &plan, source);
        let old_native_id = plan
            .items
            .iter()
            .find(|i| i.node.source == Some(source))
            .unwrap()
            .node
            .id;
        let retained = unsafe { Owned::take(send0(button, c"retain"), main) };
        // The actual executable handler queries cached native values before it
        // mutates semantics. Dispatch must fence BEFORE this user code runs.
        let weak = Rc::downgrade(&owner);
        let hits = count.clone();
        let action = owner
            .borrow()
            .tree
            .borrow_mut()
            .actions_mut()
            .register_local(move |_| {
                unsafe { inert(button) };
                let owner = weak.upgrade().unwrap();
                let shared = owner.borrow().shared.clone();
                assert_eq!(drain(&owner, &shared), None);
                owner
                    .borrow()
                    .tree
                    .borrow_mut()
                    .set_button_label(source, "handler mutation");
                if mode == Mode::PressRepublish {
                    owner.borrow_mut().publish();
                }
                hits.set(hits.get() + 1);
            });
        mutate(&pilot, || {
            if let NodeKind::Button(button) = &mut owner
                .borrow()
                .tree
                .borrow_mut()
                .get_mut(source)
                .unwrap()
                .kind
            {
                button.on_press = Some(action);
            }
        });
        pilot.borrow_mut().publish(&owner);
        unsafe { send1::<_, ()>(button, c"setAccessibilityFocused:", boolean(true)) };
        assert_eq!(dispatch(&owner, &pilot), Some(Verdict::Applied));
        pilot.borrow_mut().publish(&owner);
        let token = pilot.borrow_mut().pending.take().unwrap();
        assert!(token.layout && token.focus);
        if mode == Mode::Read {
            // Same session and numeric generation cannot authorize another
            // owner's batch. Its Weak identity also prevents allocation reuse.
            let other = Rc::new(RefCell::new(Owner::new(9605, Rc::new(Cell::new(0)))));
            let other_pilot = Rc::new(RefCell::new(Pilot::new(
                main,
                other.borrow().shared.clone(),
            )));
            other_pilot.borrow_mut().enable(true);
            for _ in 0..4 {
                other_pilot.borrow_mut().publish(&other);
            }
            assert_eq!(other_pilot.borrow().attached, Some(token.generation));
            assert!(!post(&other, &other_pilot, token.clone()));
            assert_eq!(other_pilot.borrow().posted, 0);
            assert!(other_pilot.borrow().pending.is_some());
            assert!(flush(&other, &other_pilot));
            other_pilot.borrow_mut().close();
        }
        let original_frame = unsafe { frame(button) };
        let notices = Cell::new(0);
        let callback = |target, notification| {
            consistent(&owner, &pilot);
            let focus =
                notification == unsafe { NSAccessibilityFocusedUIElementChangedNotification };
            assert_eq!(notification, unsafe {
                if focus {
                    NSAccessibilityFocusedUIElementChangedNotification
                } else {
                    NSAccessibilityLayoutChangedNotification
                }
            });
            assert_eq!(
                target,
                if focus {
                    button
                } else {
                    pilot.borrow().host.view.0
                }
            );
            notices.set(notices.get() + 1);
            // No recursive posting, and no loss of a newly pending batch.
            assert!(!flush(&owner, &pilot));
            assert!(!post(&owner, &pilot, token.clone()));
            if mode == Mode::Read || (mode == Mode::CloseFocus && !focus) {
                return;
            }
            assert_eq!(focus, mode == Mode::CloseFocus);
            match mode {
                Mode::Press | Mode::PressRepublish | Mode::Focus => {
                    if matches!(mode, Mode::Press | Mode::PressRepublish) {
                        assert!(unsafe { perform(button) });
                    } else {
                        unsafe {
                            send1::<_, ()>(button, c"setAccessibilityFocused:", boolean(true))
                        };
                    }
                    let request = shared.lock().unwrap().pending.unwrap();
                    let verdict = if mode == Mode::PressRepublish {
                        Verdict::Superseded
                    } else {
                        Verdict::Applied
                    };
                    assert_eq!(dispatch(&owner, &pilot), Some(verdict));
                    assert_eq!(shared.lock().unwrap().ack, Some((request, verdict)));
                    unsafe { inert(button) };
                    pilot.borrow_mut().publish(&owner);
                }
                Mode::RepublishSame => {
                    pilot.borrow_mut().publish(&owner);
                }
                Mode::Rename | Mode::Remove | Mode::ReplaceTree | Mode::Move => {
                    // This is the owner event boundary: queries are inert both
                    // immediately before AND inside/after the actual mutation.
                    assert!(unsafe { perform(button) });
                    let pending = shared.lock().unwrap().pending.unwrap();
                    mutate(&pilot, || {
                        unsafe { inert(button) };
                        assert_eq!(
                            shared.lock().unwrap().ack,
                            Some((pending, Verdict::Rejected))
                        );
                        match mode {
                            Mode::Rename => {
                                owner
                                    .borrow()
                                    .tree
                                    .borrow_mut()
                                    .set_button_label(source, "observer mutation");
                            }
                            Mode::Remove => {
                                owner.borrow().tree.borrow_mut().remove_node(source);
                            }
                            Mode::ReplaceTree => {
                                let next = Owner::new(9605, count.clone());
                                owner.borrow_mut().replace_tree(next.tree, next.source);
                            }
                            Mode::Move => unsafe {
                                send1::<_, ()>(
                                    pilot.borrow().host.window.0,
                                    c"setFrameOrigin:",
                                    Point { x: 210.0, y: 190.0 },
                                );
                            },
                            _ => unreachable!(),
                        }
                        unsafe { inert(button) };
                        assert!(unsafe { child_ids(pilot.borrow().host.view.0) }.is_empty());
                    });
                    let plan = pilot.borrow_mut().publish(&owner).unwrap();
                    if mode == Mode::Move {
                        assert_ne!(unsafe { frame(button) }, original_frame);
                    } else if mode == Mode::ReplaceTree {
                        let new_button = object_for(&pilot.borrow(), &plan, owner.borrow().source);
                        assert_ne!(new_button, retained.0);
                        assert!(!plan.items.iter().any(|i| i.node.id == old_native_id));
                    }
                }
                Mode::MissedMove => unsafe {
                    // Negative control: later review cannot retroactively fix
                    // cached queries when a host bypasses pre-invalidation.
                    send1::<_, ()>(
                        pilot.borrow().host.window.0,
                        c"setFrameOrigin:",
                        Point { x: 220.0, y: 180.0 },
                    );
                    assert_eq!(frame(button), original_frame);
                },
                Mode::Disable => pilot.borrow_mut().enable(false),
                Mode::CloseLayout | Mode::CloseFocus => pilot.borrow_mut().close(),
                Mode::Failure => std::panic::resume_unwind(Box::new("controlled observer failure")),
                Mode::Read => unreachable!(),
            }
            assert!(!flush(&owner, &pilot));
        };
        let observer = Observer::new(main, &callback);
        let late = observer.retained(main);
        let outcome = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            post_with(&owner, &pilot, token.clone(), |target, notification| {
                observer.emit(target, notification)
            })
        }));
        if mode == Mode::Failure {
            let failure = outcome.unwrap_err();
            assert_eq!(
                failure.downcast_ref::<&str>(),
                Some(&"controlled observer failure")
            );
            pilot.borrow_mut().publish(&owner);
        } else {
            assert_eq!(outcome.unwrap(), mode == Mode::Read, "{mode:?}");
        }
        assert_eq!(
            notices.get(),
            if matches!(mode, Mode::Read | Mode::CloseFocus) {
                2
            } else {
                1
            },
            "{mode:?}"
        );
        assert!(!pilot.borrow().posting);
        assert!(!post(&owner, &pilot, token.clone()));
        assert_eq!(
            count.get(),
            usize::from(matches!(mode, Mode::Press | Mode::PressRepublish))
        );
        if matches!(
            mode,
            Mode::Press
                | Mode::PressRepublish
                | Mode::Failure
                | Mode::Focus
                | Mode::RepublishSame
                | Mode::Rename
                | Mode::Move
                | Mode::Remove
                | Mode::ReplaceTree
        ) {
            let pending = pilot.borrow().pending.clone().unwrap();
            assert!(pending.generation > token.generation);
            assert_eq!(
                pending.layout,
                matches!(
                    mode,
                    Mode::Press
                        | Mode::PressRepublish
                        | Mode::Rename
                        | Mode::Move
                        | Mode::Remove
                        | Mode::ReplaceTree
                )
            );
            assert_eq!(
                pending.focus,
                !matches!(mode, Mode::Remove | Mode::ReplaceTree)
            );
            assert!(flush(&owner, &pilot));
            // Once posted, an identical publication remains quiet.
            let posted = pilot.borrow().posted;
            pilot.borrow_mut().publish(&owner);
            assert!(flush(&owner, &pilot));
            assert_eq!(pilot.borrow().posted, posted);
        }
        if matches!(
            mode,
            Mode::MissedMove
                | Mode::Remove
                | Mode::ReplaceTree
                | Mode::Disable
                | Mode::CloseLayout
                | Mode::CloseFocus
        ) {
            unsafe { inert(retained.0) };
        }
        pilot.borrow_mut().close();
        unsafe { inert(retained.0) };
        drop(observer);
        assert!(observer::empty());
        // A retained native observer called after unregister finds no Rust
        // context, even with nil payload; no stale pointer can be dereferenced.
        unsafe {
            send1::<_, ()>(
                late.0,
                c"observeNotification:",
                ptr::null_mut::<std::ffi::c_void>(),
            )
        };
        assert_eq!(
            notices.get(),
            if matches!(mode, Mode::Read | Mode::CloseFocus) {
                2
            } else {
                1
            }
        );
        assert!(REGISTRY.with(|r| r.borrow().is_empty()));
        // Retire the assertion handler's test-only raw target before releasing
        // the retained object that bounds that assertion pointer's lifetime.
        drop(pilot);
        drop(owner);
        drop(retained);
        println!(
            "macos_a11y_notification_reentry: {mode:?} passed; observers={}",
            notices.get()
        );
    }
    let allocated = CREATED.load(Ordering::SeqCst) - created;
    let deallocated = DESTROYED.load(Ordering::SeqCst) - destroyed;
    assert_eq!(allocated, deallocated, "reentry graph leaked");
    println!("macos_a11y_notification_reentry: {} controlled native cases passed; created={allocated}, deallocated={deallocated}", modes.len());
}
