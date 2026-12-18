//! Actual public WgpuApp owner update/flush -> existing native pilot.
//! No winit dispatch admission, new semantic tree, native library or Focus route.
use super::*;
use cases::{child_ids, inert, object_for};
use mikui_core::components::Mikui as CoreMikui;
use mikui_graphics::WgpuApp;
use mikui_runtime::TextVariant;

struct FrameHost {
    app: Rc<RefCell<WgpuApp>>,
    core: Rc<RefCell<CoreMikui>>,
    projection: NativeProjection,
    walk: Option<WalkSnapshot>,
    revision: Option<u64>,
    source: NodeId,
}
impl FrameHost {
    fn flush(&mut self, pilot: &Rc<RefCell<Pilot<'_>>>, change: impl FnOnce()) -> Option<Plan> {
        let (_, walk) =
            WgpuApp::update_owner_frame(&self.app, || pilot.borrow_mut().invalidate(), change);
        self.walk = walk;
        let walk = self.walk.as_ref()?;
        let plan = {
            let core = self.core.borrow();
            let tree = core.tree();
            self.revision = tree.subtree_revision(tree.root());
            let access = compute_accessibility_tree(tree, &walk.layout);
            let snapshot = self
                .projection
                .update(&access, "Public owner flush", walk.focused_node, |node| {
                    let executable = tree.get(node.id).is_some_and(|node| match &node.kind {
                        NodeKind::Button(button) => button
                            .on_press
                            .is_some_and(|a| tree.actions().get(a).is_some()),
                        _ => false,
                    });
                    HostActions {
                        focus: false,
                        press: node.id == self.source
                            && walk.frames.get(node.id).is_ok()
                            && executable,
                    }
                })
                .unwrap()
                .clone();
            let shared = pilot.borrow().shared.clone();
            shared.lock().unwrap().snapshot = Some(snapshot.clone());
            Plan::from_walk(tree, walk, &snapshot)
        };
        pilot.borrow_mut().attach_plan(plan, walk.frames.viewport())
    }

    // Test owner admission only. Resolve against the live canonical tree and
    // this flush's hit route before invalidating; execute outside ALL borrows.
    fn press(&mut self, pilot: &Rc<RefCell<Pilot<'_>>>) -> Verdict {
        let shared = pilot.borrow().shared.clone();
        let request = {
            let mut mailbox = shared.lock().unwrap();
            assert!(!mailbox.running);
            let request = mailbox.pending.take().unwrap();
            assert!(mailbox.current(request));
            mailbox.running = true;
            request
        };
        let handler = {
            let app = self.app.borrow();
            let core = self.core.borrow();
            let tree = core.tree();
            assert_eq!(self.revision, tree.subtree_revision(tree.root()));
            let fresh = compute_accessibility_tree(tree, &self.walk.as_ref().unwrap().layout);
            let source = self
                .projection
                .resolve_request(request.target, request.action, &fresh, |node| HostActions {
                    focus: false,
                    press: node.id == self.source,
                })
                .unwrap();
            assert_eq!(source, self.source);
            assert_eq!(request.action, NativeAction::Press);
            let NodeKind::Button(button) = &tree.get(source).unwrap().kind else {
                unreachable!()
            };
            let hit = app
                .hit_test_entries()
                .iter()
                .find(|h| h.node == source && !h.disabled)
                .unwrap();
            assert_eq!(hit.action, button.on_press);
            tree.actions().get(hit.action.unwrap()).unwrap().clone()
        };
        self.flush(pilot, || {
            assert!(pilot.try_borrow_mut().is_ok());
            assert!(shared.try_lock().is_ok());
            (handler.borrow_mut())(&mut RuntimeCtx::default());
        })
        .unwrap();
        // One owner boundary fence, no extra publication fence. An additional
        // reentrant update would supersede this request's completion generation.
        let mut mailbox = shared.lock().unwrap();
        let verdict =
            if request.generation.checked_add(1) == Some(mailbox.generation) && !mailbox.closed {
                Verdict::Applied
            } else {
                Verdict::Superseded
            };
        mailbox.running = false;
        mailbox.ack = Some((request, verdict));
        verdict
    }
}

pub(super) fn exercise(main: &Main) {
    let created = CREATED.load(Ordering::SeqCst);
    let destroyed = DESTROYED.load(Ordering::SeqCst);
    {
        let _pool = Pool::new(main);
        let mut tree = AppTree::new();
        let group = tree.push_view(tree.root(), "w-64 h-48").unwrap();
        let label = tree
            .push_text(group, "Owner flush", TextVariant::Body, "h-8")
            .unwrap();
        let action = tree.actions_mut().register_local(|_| {});
        let source = tree
            .push_button(
                group,
                "Before",
                ButtonVariant::Primary,
                "w-40 h-16",
                Some(action),
            )
            .unwrap();
        let clipped = tree.push_view(tree.root(), "w-64 h-48").unwrap();
        let mut app = WgpuApp::with_app_tree(
            CoreMikui::with_tree(tree),
            WgpuRendererRegistry::with_defaults(),
        );
        app.set_surface_size(400, 240, 1.0);
        let core = app.core().unwrap().clone();
        let app = Rc::new(RefCell::new(app));
        let mut host = FrameHost {
            app: app.clone(),
            core: core.clone(),
            projection: NativeProjection::default(),
            walk: None,
            revision: None,
            source,
        };
        let shared = Arc::new(Mutex::new(Mailbox {
            session: 9605,
            ..Mailbox::default()
        }));
        let pilot = Rc::new(RefCell::new(Pilot::new(main, shared.clone())));
        pilot.borrow_mut().enable(true);
        let plan = host.flush(&pilot, || {}).unwrap();
        assert!(plan.unsupported.is_empty());
        assert_eq!(plan.items.len(), 4);
        let button = object_for(&pilot.borrow(), &plan, source);
        let retained = unsafe { Owned::take(send0(button, c"retain"), main) };
        let id = plan
            .items
            .iter()
            .find(|i| i.node.source == Some(source))
            .unwrap()
            .node
            .id;
        assert_eq!(
            plan.items
                .iter()
                .find(|i| i.node.source == Some(clipped))
                .unwrap()
                .rendered
                .size
                .height,
            48.0
        );
        let group_object = object_for(&pilot.borrow(), &plan, group);
        unsafe {
            assert_eq!(
                child_ids(group_object),
                vec![object_for(&pilot.borrow(), &plan, label), button]
            );
            assert_eq!(send0::<Id>(button, c"accessibilityParent"), group_object);
            assert_eq!(
                text(button, c"accessibilityLabel").as_deref(),
                Some("Before")
            );
            assert_eq!(
                frame(button),
                plan.items.iter().find(|i| i.node.id == id).unwrap().screen
            );
        }
        assert!(
            shared
                .lock()
                .unwrap()
                .submit(id, NativeAction::Focus)
                .is_none(),
            "WgpuApp has no admitted native Focus route"
        );
        unsafe {
            assert_eq!(
                send1::<_, Bool>(
                    button,
                    c"isAccessibilitySelectorAllowed:",
                    sel_registerName(c"setAccessibilityFocused:".as_ptr())
                ),
                boolean(false)
            );
            send1::<_, ()>(button, c"setAccessibilityFocused:", boolean(true));
        }
        assert!(shared.lock().unwrap().pending.is_none());
        assert!(unsafe { perform(button) });
        let stale = shared.lock().unwrap().pending.unwrap();
        let plan = host
            .flush(&pilot, || {
                assert!(app.try_borrow_mut().is_ok());
                assert!(pilot.try_borrow_mut().is_ok());
                assert_eq!(shared.lock().unwrap().ack, Some((stale, Verdict::Rejected)));
                unsafe {
                    inert(button);
                }
                core.borrow_mut()
                    .tree_mut()
                    .set_button_label(source, "After owner update");
                unsafe {
                    inert(button);
                }
            })
            .unwrap();
        assert_eq!(object_for(&pilot.borrow(), &plan, source), button);
        assert_eq!(
            unsafe { text(button, c"accessibilityLabel") }.as_deref(),
            Some("After owner update")
        );
        assert!(
            !app.borrow_mut().update_frame(),
            "normal owner flush cleared dirty"
        );
        // The real local handler borrows the same app/core/native adapter and
        // mailbox, sees inert queries, and mutates the canonical tree itself.
        let calls = Rc::new(Cell::new(0));
        let count = calls.clone();
        let weak_app = Rc::downgrade(&app);
        let weak_core = Rc::downgrade(&core);
        let mailbox = shared.clone();
        let handler = move |_: &mut RuntimeCtx| {
            assert!(weak_app.upgrade().unwrap().try_borrow_mut().is_ok());
            assert!(mailbox.try_lock().unwrap().running);
            unsafe {
                inert(button);
            }
            count.set(count.get() + 1);
            weak_core
                .upgrade()
                .unwrap()
                .borrow_mut()
                .tree_mut()
                .set_button_label(source, "Handler ran");
        };
        host.flush(&pilot, || {
            let handler = core
                .borrow_mut()
                .tree_mut()
                .actions_mut()
                .register_local(handler);
            core.borrow_mut().tree_mut().set_button_props(
                source,
                "Press",
                ButtonVariant::Primary,
                Some(handler),
            );
        })
        .unwrap();
        assert!(unsafe { perform(button) });
        assert_eq!(host.press(&pilot), Verdict::Applied);
        assert_eq!(calls.get(), 1);
        assert_eq!(
            unsafe { text(button, c"accessibilityLabel") }.as_deref(),
            Some("Handler ran")
        );
        #[cfg(feature = "offscreen")]
        if std::env::var_os("MIKUI_A11Y_HOST_CAPTURE_DIR").is_some() {
            let app = app.borrow();
            capture_scene(
                app.scene(),
                app.text_system().as_ref(),
                host.walk.as_ref().unwrap().layout.get(source).unwrap(),
                9605,
                "public-owner-flush",
            );
        }
        host.flush(&pilot, || {
            core.borrow_mut().tree_mut().remove_node(group);
        })
        .unwrap();
        unsafe {
            inert(retained.0);
        }
        assert!(!pilot.borrow().objects.contains_key(&id));
        assert!(shared
            .lock()
            .unwrap()
            .submit(id, NativeAction::Press)
            .is_none());
        pilot.borrow_mut().close();
    }
    let created = CREATED.load(Ordering::SeqCst) - created;
    let deallocated = DESTROYED.load(Ordering::SeqCst) - destroyed;
    assert_eq!(created, deallocated);
    println!("macos_a11y_owner_frame: public update/flush, pre-mutation queries, stale request and native Press passed; created={created}, deallocated={deallocated}");
}
