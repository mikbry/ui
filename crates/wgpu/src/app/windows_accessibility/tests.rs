use super::*;
use crate::WgpuRendererRegistry;
use mikui_core::components::Mikui;
use mikui_runtime::{ButtonVariant, TextVariant};
use std::cell::Cell;

const SIZE: Surface = Surface {
    width: 800,
    height: 480,
    dpi_scale: 2.0,
};

fn fixture() -> (Owner, NodeId, Rc<Cell<u32>>) {
    let calls = Rc::new(Cell::new(0));
    let count = calls.clone();
    let mut tree = AppTree::new();
    let thread = std::thread::current().id();
    let action = tree.actions_mut().register_local(move |_| {
        assert_eq!(thread, std::thread::current().id());
        count.set(count.get() + 1);
    });
    let group = tree.push_view(tree.root(), "w-64 h-40").unwrap();
    tree.push_text(group, "Status", TextVariant::Body, "h-8")
        .unwrap();
    let button = tree
        .push_button(
            group,
            "Run",
            ButtonVariant::Primary,
            "w-40 h-12",
            Some(action),
        )
        .unwrap();
    tree.push_button_with_disabled(
        group,
        "Disabled",
        ButtonVariant::Primary,
        "w-40 h-12",
        Some(action),
        true,
    )
    .unwrap();
    let mut app = WgpuApp::with_app_tree(
        Mikui::with_tree(tree),
        WgpuRendererRegistry::with_defaults(),
    );
    app.set_ui_scale(1.25);
    (Owner::new(app).unwrap(), button, calls)
}

fn frame(owner: &mut Owner) -> NativeSnapshot {
    let result = owner
        .turn(
            SIZE,
            || {},
            |_| {},
            |_| true,
            |snapshot, _, _, _| snapshot.clone(),
        )
        .unwrap();
    owner
        .inbox
        .lock()
        .unwrap()
        .publish(&owner.published.as_ref().unwrap().providers);
    result
}

fn provider(owner: &Owner, id: NativeNodeId) -> u64 {
    owner.published.as_ref().unwrap().providers.ids[&id]
}

fn generation(owner: &Owner) -> Arc<Admissions> {
    owner
        .published
        .as_ref()
        .unwrap()
        .providers
        .admissions
        .clone()
}

fn find(snapshot: &NativeSnapshot, name: &str) -> NativeNodeId {
    snapshot
        .iter()
        .find(|node| node.name.as_deref() == Some(name))
        .unwrap()
        .id
}

#[test]
fn same_walk_bounds_actions_and_owner_dispatch() {
    let (mut owner, source, calls) = fixture();
    let initial = frame(&mut owner);
    let button = find(&initial, "Run");
    let disabled = find(&initial, "Disabled");
    assert_eq!(initial.focus, NativeNodeId::WINDOW);
    assert_eq!(
        initial.get(button).unwrap().actions,
        [NativeAction::Focus, NativeAction::Press]
    );
    assert!(initial.get(disabled).unwrap().actions.is_empty());
    let published = owner.published.as_ref().unwrap();
    let walk = &published.walk;
    assert_eq!(SIZE.bounds(walk, None), [0., 0., 800., 480.]);
    assert_eq!(SIZE.bounds(walk, Some(source)), [0., 50., 160., 140.]);
    assert!(published
        .resolve(&owner.app.borrow(), SIZE, (disabled, NativeAction::Press))
        .is_none());
    let inbox = owner.inbox.clone();
    let target = provider(&owner, button);
    let current = generation(&owner);
    std::thread::spawn(move || {
        assert!(inbox
            .lock()
            .unwrap()
            .enqueue(&current, target, NativeAction::Focus));
    })
    .join()
    .unwrap();
    assert_eq!(owner.app.borrow().focused_node, None);
    let focused = Cell::new(false);
    let focus = owner.turn(
        SIZE,
        || focused.set(true),
        |_| {},
        |_| true,
        |snapshot, _, _, _| snapshot.focus,
    );
    assert!(focused.get());
    assert_eq!(focus, Some(button));
    owner
        .inbox
        .lock()
        .unwrap()
        .publish(&owner.published.as_ref().unwrap().providers);
    assert!(owner
        .inbox
        .lock()
        .unwrap()
        .enqueue(&generation(&owner), target, NativeAction::Press));
    assert_eq!(calls.get(), 0);
    assert_eq!(frame(&mut owner).focus, button);
    frame(&mut owner);
    assert_eq!(calls.get(), 1);
}

#[test]
fn failed_frames_fence_actions_without_committing_identity_or_stale_geometry() {
    let (mut owner, source, _) = fixture();
    let button = find(&frame(&mut owner), "Run");
    let core = owner.app.borrow().core().unwrap().clone();
    let set = |class| {
        core.borrow_mut()
            .tree_mut()
            .set_class(source, class)
            .unwrap();
    };
    let inbox = owner.inbox.clone();
    let target = provider(&owner, button);
    let initial = generation(&owner);
    let request = (button, NativeAction::Press);
    assert!(owner
        .turn(
            SIZE,
            || {},
            |_| set("hidden"),
            |_| {
                assert!(!inbox
                    .lock()
                    .unwrap()
                    .enqueue(&initial, target, NativeAction::Press));
                false
            },
            |_, _, _, _| ()
        )
        .is_none());
    assert!(!inbox
        .lock()
        .unwrap()
        .enqueue(&initial, target, NativeAction::Press));
    set("h-12");
    assert_eq!(find(&frame(&mut owner), "Run"), button);
    assert!(owner
        .turn(
            SIZE,
            || {},
            |_| {},
            |_| {
                set("hidden");
                true
            },
            |_, _, _, _| ()
        )
        .is_none());
    assert!(frame(&mut owner).get(button).is_none());
    set("h-12");
    assert_ne!(find(&frame(&mut owner), "Run"), button);
    assert!(owner
        .published
        .as_ref()
        .unwrap()
        .resolve(&owner.app.borrow(), SIZE, request)
        .is_none());
}

#[test]
fn clipped_frames_retire_ids_and_never_fall_back_to_layout() {
    let (mut owner, source, _) = fixture();
    let first = find(&frame(&mut owner), "Run");
    let mut resize = |height| {
        let surface = Surface { height, ..SIZE };
        owner
            .turn(
                surface,
                || {},
                |_| {},
                |_| true,
                |snapshot, walk, _, _| {
                    assert!(walk.layout.get(source).is_some());
                    snapshot
                        .get(first)
                        .map(|_| surface.bounds(walk, Some(source)))
                },
            )
            .unwrap()
    };
    assert_eq!(resize(120), Some([0., 50., 160., 120.]));
    assert_eq!(resize(40), None);
    assert_ne!(find(&frame(&mut owner), "Run"), first);
}

#[test]
fn reject_stale_routes_replacement_and_teardown() {
    let (mut owner, source, calls) = fixture();
    let button = find(&frame(&mut owner), "Run");
    let target = provider(&owner, button);
    let inbox = owner.inbox.clone();
    let core = owner.app.borrow().core().unwrap().clone();
    assert!(inbox
        .lock()
        .unwrap()
        .enqueue(&generation(&owner), target, NativeAction::Press));
    core.borrow_mut()
        .tree_mut()
        .set_button_state(source, "Run", true);
    assert!(frame(&mut owner).get(button).unwrap().actions.is_empty());
    core.borrow_mut()
        .tree_mut()
        .set_button_state(source, "Run", false);
    frame(&mut owner);
    let target = provider(&owner, button);
    assert!(inbox
        .lock()
        .unwrap()
        .enqueue(&generation(&owner), target, NativeAction::Press));
    let action = owner.published.as_ref().unwrap().buttons[&source].action;
    core.borrow_mut()
        .tree_mut()
        .actions_mut()
        .remove(action)
        .unwrap();
    assert!(frame(&mut owner).get(button).unwrap().actions.is_empty());
    assert_eq!(calls.get(), 0);
    let (replacement, _, replacement_calls) = fixture();
    *core.borrow_mut() = replacement.app.borrow().core().unwrap().take();
    let returned = find(&frame(&mut owner), "Run");
    assert_ne!(returned, button);
    assert!(inbox.lock().unwrap().enqueue(
        &generation(&owner),
        provider(&owner, returned),
        NativeAction::Press
    ));
    let current = generation(&owner);
    drop(owner);
    assert!(!inbox
        .lock()
        .unwrap()
        .enqueue(&current, target, NativeAction::Press));
    assert!(inbox.lock().unwrap().pending.is_none());
    assert_eq!(replacement_calls.get(), 0);
}

#[cfg(all(target_os = "windows", feature = "windows-accessibility"))]
#[test]
fn complete_accesskit_updates_map_labels_focus_and_actions() {
    use accesskit::{Action, Live, NodeId as Id, Role, TreeId};
    let (mut owner, source, _) = fixture();
    let tree = owner
        .turn(
            SIZE,
            || {},
            |app| {
                app.set_focused_node(Some(source));
            },
            |_| true,
            |snapshot, walk, _, providers| {
                let status = snapshot.get(find(snapshot, "Status")).unwrap().source;
                mapping::update(snapshot, walk, SIZE, status, providers)
            },
        )
        .unwrap();
    assert_eq!(tree.tree_id, TreeId::ROOT);
    assert_eq!(tree.tree.as_ref().unwrap().root, Id(0));
    let [(root, window), (group_id, group), (text_id, label), (id, button), (disabled_id, disabled)] =
        tree.nodes.as_slice()
    else {
        panic!("incomplete update");
    };
    assert_eq!((*root, window.role()), (Id(0), Role::Window));
    assert_eq!(window.children(), &[*group_id]);
    assert_eq!(group.children(), &[*text_id, *id, *disabled_id]);
    assert_eq!(label.role(), Role::Label);
    assert_eq!(label.value(), Some("Status"));
    assert_eq!(label.live(), Some(Live::Polite));
    assert_eq!(tree.focus, *id);
    assert_eq!(button.role(), Role::Button);
    assert_eq!(button.label(), Some("Run"));
    assert!(button.supports_action(Action::Focus) && button.supports_action(Action::Click));
    assert_eq!(button.bounds().unwrap().height(), 90.);
    assert!(disabled.is_disabled());
    assert!(!disabled.supports_action(Action::Click));
    let empty = mapping::empty();
    assert_eq!(empty.focus, *root);
    assert_eq!(empty.nodes.len(), 1);
    assert!(empty.nodes[0].1.children().is_empty());

    // Delay the exact request the provider constructed for this button until
    // after publishing a different handler on the same projected node.
    use accesskit::ActionRequest;
    let initial = generation(&owner);
    let callback = uia::Actions {
        inbox: owner.inbox.clone(),
        wake: || true,
    };
    let request = ActionRequest {
        action: Action::Click,
        target_node: *id,
        target_tree: tree.tree_id,
        data: None,
    };
    let next = owner
        .turn(
            SIZE,
            || {},
            |app| {
                let mut core = app.core().unwrap().borrow_mut();
                let tree = core.tree_mut();
                let action = tree.actions_mut().register_local(|_| {});
                assert!(tree.set_button_props(source, "Run", ButtonVariant::Primary, Some(action)));
            },
            |_| true,
            |snapshot, walk, _, providers| mapping::update(snapshot, walk, SIZE, None, providers),
        )
        .unwrap();
    let (new_id, _) = next
        .nodes
        .iter()
        .find(|(_, n)| n.label() == Some("Run"))
        .unwrap();
    assert_ne!(new_id, id);
    assert_eq!(next.focus, *new_id);
    assert!(next
        .nodes
        .iter()
        .find(|(i, _)| i == group_id)
        .unwrap()
        .1
        .children()
        .contains(new_id));
    let providers = &owner.published.as_ref().unwrap().providers;
    owner.inbox.lock().unwrap().publish(providers);
    let fresh = ActionRequest {
        target_node: *new_id,
        ..request.clone()
    };
    callback.do_action(&initial, request);
    assert!(owner.inbox.lock().unwrap().pending.is_none());
    callback.do_action(&providers.admissions, fresh);
    assert_eq!(
        owner.inbox.lock().unwrap().pending,
        Some((providers.admissions[&new_id.0].0, NativeAction::Press))
    );
}

#[test]
fn delayed_provider_request_cannot_follow_a_rebound_button() {
    let (mut owner, source, original) = fixture();
    let button = find(&frame(&mut owner), "Run");
    let old = provider(&owner, button);
    let inbox = owner.inbox.clone();
    // Delay admission after the provider has released its tree read lock.
    let initial = generation(&owner);
    let (release, wait) = std::sync::mpsc::channel();
    let callback = std::thread::spawn(move || {
        wait.recv().unwrap();
        let mut inbox = inbox.lock().unwrap();
        assert!(!inbox.enqueue(&initial, old, NativeAction::Press));
        assert!(!inbox.enqueue(&initial, old, NativeAction::Focus));
    });

    let replacement = Rc::new(Cell::new(0));
    let calls = replacement.clone();
    let core = owner.app.borrow().core().unwrap().clone();
    {
        let mut core = core.borrow_mut();
        let tree = core.tree_mut();
        let action = tree
            .actions_mut()
            .register_local(move |_| calls.set(calls.get() + 1));
        assert!(tree.set_button_props(source, "Run", ButtonVariant::Primary, Some(action)));
    }
    assert_eq!(find(&frame(&mut owner), "Run"), button);
    let new = provider(&owner, button);
    assert_ne!(new, old);
    release.send(()).unwrap();
    callback.join().unwrap();
    frame(&mut owner);
    assert_eq!((original.get(), replacement.get()), (0, 0));
    assert_eq!(provider(&owner, button), new);
    assert!(owner
        .inbox
        .lock()
        .unwrap()
        .enqueue(&generation(&owner), new, NativeAction::Press));
    frame(&mut owner);
    assert_eq!((original.get(), replacement.get()), (0, 1));
}

#[test]
fn delayed_invoke_and_focus_cannot_cross_a_failed_frame_and_retry() {
    for action in [NativeAction::Press, NativeAction::Focus] {
        let (mut owner, source, calls) = fixture();
        let button = find(&frame(&mut owner), "Run");
        let target = provider(&owner, button);
        let resolved = generation(&owner);
        let inbox = owner.inbox.clone();
        let (release, wait) = std::sync::mpsc::channel();
        let delayed = std::thread::spawn(move || {
            wait.recv().unwrap();
            inbox.lock().unwrap().enqueue(&resolved, target, action)
        });

        assert!(owner
            .turn(SIZE, || {}, |_| {}, |_| false, |_, _, _, _| ())
            .is_none());
        assert_eq!(find(&frame(&mut owner), "Run"), button);
        assert_eq!(provider(&owner, button), target);
        release.send(()).unwrap();
        assert!(!delayed.join().unwrap());
        assert!(owner.inbox.lock().unwrap().pending.is_none());
        assert_eq!(frame(&mut owner).focus, NativeNodeId::WINDOW);
        assert_eq!(calls.get(), 0);

        assert!(owner
            .inbox
            .lock()
            .unwrap()
            .enqueue(&generation(&owner), target, action));
        frame(&mut owner);
        frame(&mut owner);
        assert_eq!(calls.get(), u32::from(action == NativeAction::Press));
        assert_eq!(
            owner.app.borrow().focused_node,
            (action == NativeAction::Focus).then_some(source)
        );
    }
}

#[test]
fn presentation_cannot_publish_withdrawn_or_replaced_handlers_at_the_same_revision() {
    for replace in [false, true] {
        let (mut owner, source, calls) = fixture();
        let button = find(&frame(&mut owner), "Run");
        let old = provider(&owner, button);
        let published = owner.published.as_ref().unwrap();
        let action = published.buttons[&source].action;
        let core = owner.app.borrow().core().unwrap().clone();
        let result = owner.turn(
            SIZE,
            || {},
            |_| {},
            |_| {
                let mut core = core.borrow_mut();
                let tree = core.tree_mut();
                let revision = tree.subtree_revision(tree.root());
                let epoch = tree.epoch();
                let registry = tree.actions_mut();
                if replace {
                    *registry = Default::default();
                    assert_eq!(registry.register_local(|_| panic!("stale invoke")), action);
                } else {
                    registry.remove(action).unwrap();
                }
                assert_eq!(revision, tree.subtree_revision(tree.root()));
                assert_eq!(epoch, tree.epoch());
                assert!(!tree.is_dirty());
                true
            },
            |snapshot, _, _, _| {
                assert_eq!(
                    snapshot.get(button).unwrap().actions,
                    [NativeAction::Focus, NativeAction::Press]
                );
            },
        );
        assert!(result.is_none());
        assert_eq!(provider(&owner, button), old);
        assert!(!owner.inbox.lock().unwrap().enqueue(
            &generation(&owner),
            old,
            NativeAction::Focus
        ));
        let next = frame(&mut owner);
        assert_eq!(next.get(button).unwrap().actions.is_empty(), !replace);
        assert_ne!(provider(&owner, button), old);
        assert!(!owner.inbox.lock().unwrap().enqueue(
            &generation(&owner),
            old,
            NativeAction::Press
        ));
        assert_eq!(calls.get(), 0);
    }
}

#[test]
fn destruction_during_present_cannot_reopen_ingress() {
    let (mut owner, _, calls) = fixture();
    let button = find(&frame(&mut owner), "Run");
    let target = provider(&owner, button);
    let inbox = owner.inbox.clone();
    let result = owner.turn(
        SIZE,
        || {},
        |_| {},
        |_| {
            inbox.lock().unwrap().close();
            true
        },
        |_, _, _, _| (),
    );
    assert!(result.is_none());
    inbox
        .lock()
        .unwrap()
        .publish(&owner.published.as_ref().unwrap().providers);
    assert!(!inbox
        .lock()
        .unwrap()
        .enqueue(&generation(&owner), target, NativeAction::Press));
    assert!(owner
        .turn(
            SIZE,
            || {},
            |_| panic!("dead window"),
            |_| true,
            |_, _, _, _| ()
        )
        .is_none());
    assert_eq!(calls.get(), 0);
}

#[test]
fn progress_is_a_visible_leaf_with_no_admissions_across_presentations() {
    use mikui_core::components::{Progress, View};
    let core = Mikui::new().child(
        View::new()
            .class("w-64 h-40")
            .child(
                Progress::new("Upload")
                    .max(7.5)
                    .value(1.125)
                    .class("w-40 h-2"),
            )
            .child(Progress::new("Sync").disabled(true)),
    );
    let mut owner = Owner::new(WgpuApp::with_app_tree(
        core,
        WgpuRendererRegistry::with_defaults(),
    ))
    .unwrap();
    let initial = frame(&mut owner);
    let id = find(&initial, "Upload");
    let sync = find(&initial, "Sync");
    let source = initial.get(id).unwrap().source.unwrap();
    let first = provider(&owner, id);
    assert_eq!(initial.iter().count(), 4);
    assert_eq!(initial.focus, NativeNodeId::WINDOW);
    assert_eq!(initial.range(id).unwrap().value, Some(1.125));
    assert_eq!(initial.range(id).unwrap().max, 7.5);
    assert!(initial.get(sync).unwrap().disabled);
    assert_eq!(initial.range(sync).unwrap().value, None);
    assert!(generation(&owner).is_empty());
    assert_eq!(
        SIZE.bounds(&owner.published.as_ref().unwrap().walk, Some(source)),
        [0., 0., 320., 16.]
    );
    let core = owner.app.borrow().core().unwrap().clone();
    let hide = |class| {
        core.borrow_mut()
            .tree_mut()
            .set_class(source, class)
            .unwrap()
    };
    assert!(owner
        .turn(
            SIZE,
            || {},
            |_| {
                hide("hidden");
            },
            |_| false,
            |_, _, _, _| ()
        )
        .is_none());
    hide("w-40 h-2");
    core.borrow_mut()
        .tree_mut()
        .set_custom_props(source, &serde_json::json!({"a11y":{"name":"Upload"}}));
    let unknown = frame(&mut owner);
    assert_eq!(unknown.range(id).unwrap().value, None);
    assert_eq!(provider(&owner, id), first);
    hide("hidden");
    assert!(frame(&mut owner).get(id).is_none());
    hide("w-40 h-2");
    let shown = frame(&mut owner);
    assert_ne!(provider(&owner, find(&shown, "Upload")), first);
}

#[test]
fn retained_progress_paint_and_native_range_follow_live_props() {
    use mikui_a11y::ReadOnlyRange;
    use mikui_core::components::{progress, Progress};
    use mikui_runtime::AccessRole;
    use serde_json::json;

    let core = Mikui::new().child(Progress::new("  Upload  ").value(25.).disabled(true));
    let source = core.tree().get(core.tree().root()).unwrap().children[0];
    let mut owner = Owner::new(WgpuApp::with_app_tree(
        core,
        WgpuRendererRegistry::with_defaults(),
    ))
    .unwrap();
    let initial = frame(&mut owner);
    let id = find(&initial, "  Upload  ");
    let first = provider(&owner, id);
    let paint = owner.app.borrow().scene().primitives.clone();
    assert!(!paint.is_empty());
    let core = owner.app.borrow().core().unwrap().clone();
    let mut props = json!({"value": 25, "max": -1, "a11y": {
        "name": "  Upload  ", "disabled": true, "description": "stale",
        "role": "button", "focusable": true, "actions": ["press"]
    }});
    for (value, status, same_paint) in [
        (json!(25), "25%", true),
        (json!(25.125), "25%", false),
        (json!("unknown"), "In progress", false),
        (json!(1e100), "In progress", false),
        (json!(150), "100%", false),
        (json!(-0.0), "0%", false),
    ] {
        props["value"] = value;
        assert!(core
            .borrow_mut()
            .tree_mut()
            .set_custom_props(source, &props));
        let snapshot = frame(&mut owner);
        let node = snapshot.get(id).unwrap();
        let state = progress::model(&props);
        assert_eq!(
            snapshot.range(id),
            Some(ReadOnlyRange {
                min: 0.,
                max: state.max(),
                value: state.value(),
            })
        );
        assert_eq!(node.description.as_deref(), Some(status));
        assert_eq!(node.role, AccessRole::ProgressBar);
        assert_eq!(node.name, initial.get(id).unwrap().name);
        assert!(node.disabled && !node.focusable && node.actions.is_empty());
        assert_eq!(provider(&owner, id), first);
        assert_eq!(owner.app.borrow().scene().primitives == paint, same_paint);
    }
    let missing = json!({"a11y": {"name": " ", "focusable": true, "actions": ["press"]}});
    assert!(core
        .borrow_mut()
        .tree_mut()
        .set_custom_props(source, &missing));
    let pending = frame(&mut owner);
    let node = pending.get(id).unwrap();
    assert_eq!(node.name.as_deref(), Some("Progress"));
    assert_eq!(node.description.as_deref(), Some("In progress"));
    assert!(!node.disabled && !node.focusable && node.actions.is_empty());
    assert_eq!(pending.range(id).unwrap().value, None);
    assert_eq!(provider(&owner, id), first);
    assert!(core.borrow_mut().tree_mut().remove_node(source).is_some());
    let removed = frame(&mut owner);
    assert!(removed.get(id).is_none());
    assert_eq!(removed.range(id), None);
}
