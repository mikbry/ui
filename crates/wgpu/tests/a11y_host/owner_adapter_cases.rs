//! Actual AppKit checks of the reusable owner pilot; all run on process main.
use super::*;
use mikui_runtime::TextVariant;
use std::time::Instant;

unsafe fn child_ids(object: Id) -> Vec<Id> {
    let array: Id = send0(object, c"accessibilityChildren");
    if array.is_null() {
        return Vec::new();
    }
    (0..send0::<usize>(array, c"count"))
        .map(|i| send1(array, c"objectAtIndex:", i))
        .collect()
}
fn object_for(pilot: &Pilot<'_>, plan: &Plan, source: NodeId) -> Id {
    pilot.objects[&plan
        .items
        .iter()
        .find(|i| i.node.source == Some(source))
        .unwrap()
        .node
        .id]
        .0
}
unsafe fn inert(object: Id) {
    assert_eq!(frame(object), Rect::default());
    assert_eq!(send0::<Id>(object, c"accessibilityParent"), ptr::null_mut());
    assert_eq!(text(object, c"accessibilityLabel"), None);
    assert_eq!(text(object, c"accessibilityValue"), None);
    assert!(child_ids(object).is_empty());
    assert_eq!(
        send0::<Bool>(object, c"isAccessibilityElement"),
        boolean(false)
    );
    assert!(!perform(object));
}
fn flush(pilot: &mut Pilot<'_>, owner: &Rc<RefCell<Owner>>) {
    if let Some(token) = pilot.pending.take() {
        assert!(pilot.post(owner, token));
    }
}
pub fn exercise(main: &Main) {
    let start = Instant::now();
    let created = CREATED.load(Ordering::SeqCst);
    let destroyed = DESTROYED.load(Ordering::SeqCst);
    {
        let _pool = Pool::new(main);
        let count = Rc::new(Cell::new(0));
        let mut fixture = Owner::new(8605, count.clone());
        let mut tree = AppTree::new();
        let group = tree.push_view(tree.root(), "w-64 h-48").unwrap();
        let label = tree
            .push_text(group, "Owner pilot", TextVariant::Body, "h-8")
            .unwrap();
        let counter = count.clone();
        let action = tree
            .actions_mut()
            .register_local(move |_| counter.set(counter.get() + 1));
        let source = tree
            .push_button(
                group,
                "Press",
                ButtonVariant::Primary,
                "w-40 h-16",
                Some(action),
            )
            .unwrap();
        // A separate top-level group preserves source-root order. Its frame
        // extends beyond the scene and must use the clipped same-layout frame.
        let second = tree.push_view(tree.root(), "w-64 h-48").unwrap();
        let scroll = tree.push_scroll_area(second, "h-4").unwrap();
        let unsupported = tree
            .push_custom(
                second,
                "dot",
                serde_json::json!({"a11y": {"role":"button", "name":"fake", "actions":["press"]}}),
                "h-4",
            )
            .unwrap();
        let descendant = tree
            .push_text(scroll, "not flattened", TextVariant::Body, "h-4")
            .unwrap();
        let field = tree
            .push_text_field(second, "value", "editable", "h-8", false, false, None)
            .unwrap();
        let nul = tree
            .push_text(second, "bad\0text", TextVariant::Body, "h-4")
            .unwrap();
        tree.set_scale(source, 1.2);
        fixture.replace_tree(Rc::new(RefCell::new(tree)), source);
        let owner = Rc::new(RefCell::new(fixture));
        let shared = owner.borrow().shared.clone();
        let pilot = Rc::new(RefCell::new(Pilot::new(main, shared.clone())));
        assert!(pilot.borrow_mut().publish(&owner).is_none());
        assert!(pilot.borrow().objects.is_empty());
        pilot.borrow_mut().enable(true);
        let plan = pilot.borrow_mut().publish(&owner).unwrap();
        assert!(plan.unsupported.contains(&(unsupported, Unsupported::Kind)));
        assert!(plan.unsupported.contains(&(scroll, Unsupported::Kind)));
        assert!(plan
            .unsupported
            .contains(&(descendant, Unsupported::Ancestor)));
        assert!(plan.unsupported.contains(&(field, Unsupported::Kind)));
        assert!(plan.unsupported.contains(&(nul, Unsupported::InteriorNul)));
        let button = object_for(&pilot.borrow(), &plan, source);
        let group_object = object_for(&pilot.borrow(), &plan, group);
        let text_object = object_for(&pilot.borrow(), &plan, label);
        let retained = unsafe { Owned::take(send0(button, c"retain"), main) };
        unsafe {
            assert_eq!(
                child_ids(pilot.borrow().host.view.0),
                vec![group_object, object_for(&pilot.borrow(), &plan, second)]
            );
            assert_eq!(child_ids(group_object), vec![text_object, button]);
            assert_eq!(send0::<Id>(button, c"accessibilityParent"), group_object);
            assert_eq!(
                text(text_object, c"accessibilityRole").as_deref(),
                Some("AXStaticText")
            );
            assert_eq!(
                text(text_object, c"accessibilityValue").as_deref(),
                Some("Owner pilot")
            );
            assert!(!perform(text_object));
            assert!(!perform(group_object));
            for item in &plan.items {
                assert_eq!(frame(pilot.borrow().objects[&item.node.id].0), item.screen);
            }
        }
        let second_frame = plan
            .items
            .iter()
            .find(|i| i.node.source == Some(second))
            .unwrap();
        assert!(second_frame.rendered.size.height < second_frame.node.bounds.unwrap().size.height);
        // Repeated publications preserve identity and coalesce an unposted
        // layout notification. Once posted, an identical snapshot is quiet.
        let plan = pilot.borrow_mut().publish(&owner).unwrap();
        assert_eq!(object_for(&pilot.borrow(), &plan, source), button);
        let token = pilot.borrow_mut().pending.take().unwrap();
        assert!(pilot.borrow_mut().post(&owner, token));
        assert!(!pilot.borrow_mut().post(&owner, token));
        assert_eq!(pilot.borrow().posted, 1);
        pilot.borrow_mut().publish(&owner);
        flush(&mut pilot.borrow_mut(), &owner);
        assert_eq!(pilot.borrow().posted, 1);
        // Real focus callback -> existing InputRouter -> mandatory redraw and
        // fresh publication; no focus notification on queue acceptance alone.
        unsafe {
            send1::<_, ()>(button, c"setAccessibilityFocused:", boolean(true));
        }
        assert_eq!(owner.borrow().router.trapped_focus_node(), None);
        assert_eq!(dispatch(&owner, &pilot), Some(Verdict::Applied));
        assert!(pilot.borrow_mut().take_redraw());
        assert!(!pilot.borrow_mut().take_redraw());
        unsafe {
            inert(button);
        }
        pilot.borrow_mut().publish(&owner);
        flush(&mut pilot.borrow_mut(), &owner);
        assert_eq!(pilot.borrow().posted, 2);
        assert_eq!(
            unsafe { send0::<Bool>(button, c"isAccessibilityFocused") },
            boolean(true)
        );
        #[cfg(feature = "offscreen")]
        if std::env::var_os("MIKUI_A11Y_HOST_CAPTURE_DIR").is_some() {
            capture(&owner.borrow(), 8605, "owner-pilot-focused");
        }
        assert!(unsafe { perform(button) });
        assert_eq!(dispatch(&owner, &pilot), Some(Verdict::Applied));
        assert_eq!(count.get(), 1);
        assert!(pilot.borrow_mut().take_redraw());
        pilot.borrow_mut().publish(&owner);
        flush(&mut pilot.borrow_mut(), &owner);
        // Pending callback is rejected BEFORE mutation; retained objects have
        // inert query values even while no replacement snapshot exists.
        assert!(unsafe { perform(button) });
        pilot.borrow_mut().invalidate();
        unsafe {
            inert(button);
        }
        assert_eq!(shared.lock().unwrap().ack.unwrap().1, Verdict::Rejected);
        owner
            .borrow()
            .tree
            .borrow_mut()
            .set_button_label(source, "Renamed");
        pilot.borrow_mut().publish(&owner);
        assert_eq!(
            unsafe { text(button, c"accessibilityLabel") }.as_deref(),
            Some("Renamed")
        );
        let stale_notice = pilot.borrow_mut().pending.take().unwrap();
        pilot.borrow_mut().publish(&owner);
        assert!(!pilot.borrow_mut().post(&owner, stale_notice));
        assert!(pilot.borrow().pending.unwrap().layout);
        // Callback runs with no owner/tree/mailbox/pilot borrow. It reenters
        // drain (blocked by running), mutates and republishes the owner.
        let weak = Rc::downgrade(&owner);
        let shared_again = shared.clone();
        let reentered = Rc::new(Cell::new(false));
        let check = reentered.clone();
        let replacement = owner
            .borrow()
            .tree
            .borrow_mut()
            .actions_mut()
            .register_local(move |_| {
                let owner = weak.upgrade().unwrap();
                assert_eq!(drain(&owner, &shared_again), None);
                let owner_ref = owner.borrow_mut();
                owner_ref
                    .tree
                    .borrow_mut()
                    .set_button_label(source, "Reentered");
                drop(owner_ref);
                owner.borrow_mut().publish();
                check.set(true);
            });
        pilot.borrow_mut().invalidate();
        if let NodeKind::Button(b) = &mut owner
            .borrow()
            .tree
            .borrow_mut()
            .get_mut(source)
            .unwrap()
            .kind
        {
            b.on_press = Some(replacement);
        }
        pilot.borrow_mut().publish(&owner);
        assert!(unsafe { perform(button) });
        assert_eq!(dispatch(&owner, &pilot), Some(Verdict::Superseded));
        assert!(pilot.borrow_mut().take_redraw());
        assert!(reentered.get());
        unsafe {
            inert(button);
        }
        assert_eq!(count.get(), 1);
        pilot.borrow_mut().publish(&owner);
        // Missed pre-invalidation is still caught before action/notification
        // execution, but cached query freshness requires the host protocol.
        let old_token = pilot.borrow_mut().pending.take().unwrap();
        unsafe {
            send1::<_, ()>(
                pilot.borrow().host.window.0,
                c"setFrameOrigin:",
                Point { x: 180.0, y: 170.0 },
            );
        }
        assert!(!pilot.borrow_mut().post(&owner, old_token));
        unsafe {
            inert(button);
        }
        pilot.borrow_mut().publish(&owner);
        // Rotated/transparent controls retire rather than fall
        // back to raw layout. Restoration keeps a still-projected native ID.
        for (rotation, opacity, expected) in [
            (0.25, 1.0, FrameError::UnsupportedRotation),
            (0.0, 0.0, FrameError::Invisible),
        ] {
            pilot.borrow_mut().invalidate();
            let owner_ref = owner.borrow();
            owner_ref.tree.borrow_mut().set_rotation(source, rotation);
            owner_ref.tree.borrow_mut().set_opacity(source, opacity);
            drop(owner_ref);
            let plan = pilot.borrow_mut().publish(&owner).unwrap();
            assert!(plan
                .unsupported
                .contains(&(source, Unsupported::Geometry(expected))));
            unsafe {
                inert(retained.0);
            }
        }
        pilot.borrow_mut().invalidate();
        owner.borrow().tree.borrow_mut().set_opacity(source, 1.0);
        owner.borrow().tree.borrow_mut().set_rotation(source, 0.0);
        let plan = pilot.borrow_mut().publish(&owner).unwrap();
        let fresh_button = object_for(&pilot.borrow(), &plan, source);
        assert_ne!(fresh_button, retained.0);
        owner.borrow_mut().publish();
        assert!(!unsafe { perform(fresh_button) });
        assert!(!pilot.borrow_mut().review(&owner));
        unsafe {
            inert(fresh_button);
        }
        pilot.borrow_mut().publish(&owner);
        // Arena reuse, empty native graph, disable/reactivate and closed-session
        // rejection all use the same pilot, not another attachment fixture.
        let old_id = plan
            .items
            .iter()
            .find(|i| i.node.source == Some(source))
            .unwrap()
            .node
            .id;
        pilot.borrow_mut().invalidate();
        owner.borrow().tree.borrow_mut().remove_node(group);
        let new_source = owner
            .borrow()
            .tree
            .borrow_mut()
            .push_button(
                second,
                "new",
                ButtonVariant::Primary,
                "h-8",
                Some(replacement),
            )
            .unwrap();
        assert_eq!(new_source.index(), group.index());
        assert_ne!(new_source.generation(), group.generation());
        let plan = pilot.borrow_mut().publish(&owner).unwrap();
        assert!(!plan.items.iter().any(|i| i.node.id == old_id));
        assert!(!plan
            .items
            .iter()
            .find(|i| i.node.source == Some(new_source))
            .unwrap()
            .node
            .actions
            .contains(&NativeAction::Press));
        pilot.borrow_mut().invalidate();
        owner.borrow().tree.borrow_mut().remove_node(second);
        let empty = pilot.borrow_mut().publish(&owner).unwrap();
        assert!(empty.items.is_empty());
        assert!(pilot.borrow().objects.is_empty());
        assert!(unsafe { child_ids(pilot.borrow().host.view.0) }.is_empty());
        assert_eq!(empty.focus, NativeNodeId::WINDOW);
        pilot.borrow_mut().enable(false);
        assert!(pilot.borrow().objects.is_empty());
        unsafe {
            inert(retained.0);
        }
        pilot.borrow_mut().enable(true);
        pilot.borrow_mut().publish(&owner);
        let token = pilot.borrow_mut().pending.take().unwrap();
        pilot.borrow_mut().close();
        assert!(!pilot.borrow_mut().post(&owner, token));
        pilot.borrow_mut().enable(true);
        assert!(pilot.borrow_mut().publish(&owner).is_none());
        assert!(REGISTRY.with(|r| r.borrow().is_empty()));
        drop(pilot);
        drop(retained);
    }
    let allocated = CREATED.load(Ordering::SeqCst) - created;
    let deallocated = DESTROYED.load(Ordering::SeqCst) - destroyed;
    assert_eq!(allocated, deallocated, "native object graph leaked");
    println!("macos_a11y_owner_pilot: all protocol checks passed; created={allocated}, deallocated={deallocated}, elapsed_us={}", start.elapsed().as_micros());
}
