use super::*;
use crate::WgpuRendererRegistry;
use mikui_core::components::Mikui;
use mikui_runtime::{ButtonVariant, TextVariant};
use std::cell::Cell;

pub(in crate::app) const SIZE: Surface = Surface {
    width: 800,
    height: 480,
    dpi_scale: 2.0,
};

pub(in crate::app) fn fixture() -> (Owner, NodeId, Rc<Cell<u32>>) {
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

pub(in crate::app) fn heading_fixture() -> (Owner, NodeId) {
    let (owner, _, _) = fixture();
    let core = owner.app.borrow().core().unwrap().clone();
    let root = core.borrow().tree().root();
    let title = core
        .borrow_mut()
        .tree_mut()
        .push_text(root, "Été", TextVariant::Heading4, "text-sm")
        .unwrap();
    (owner, title)
}

#[test]
fn presented_heading_preserves_level_and_source_without_actions() {
    let (mut owner, title) = heading_fixture();
    let snapshot = frame(&mut owner);
    let heading = snapshot.get(find(&snapshot, "Été")).unwrap();
    assert_eq!(heading.source, Some(title));
    assert_eq!(heading.role, mikui_runtime::AccessRole::Heading(4));
    assert!(heading.actions.is_empty());
}

fn frame(owner: &mut Owner) -> NativeSnapshot {
    frame_at(owner, SIZE)
}

fn frame_at(owner: &mut Owner, size: Surface) -> NativeSnapshot {
    let result = owner
        .turn(
            size,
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

pub(in crate::app) fn generation(owner: &Owner) -> Arc<Admissions> {
    owner
        .published
        .as_ref()
        .unwrap()
        .providers
        .admissions
        .clone()
}

pub(in crate::app) fn find(snapshot: &NativeSnapshot, name: &str) -> NativeNodeId {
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
    assert_eq!(SIZE.bounds(walk, Some(source)), [0., 60., 400., 150.]);
    let projected = initial.get(button).unwrap();
    assert_eq!(SIZE.node_bounds(walk, projected), [0., 60., 400., 150.]);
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
                    snapshot.get(first).map(|node| {
                        let bounds = surface.node_bounds(walk, node);
                        assert_eq!(bounds, surface.bounds(walk, Some(source)));
                        bounds
                    })
                },
            )
            .unwrap()
    };
    assert_eq!(resize(120), Some([0., 60., 400., 120.]));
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
    let action = owner.published.as_ref().unwrap().action_of(source);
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
        let action = published.action_of(source);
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

pub(in crate::app) fn avatar_fixture() -> Owner {
    use mikui_core::components::{Avatar, Image};
    use mikui_runtime::TextureHandle;

    let core = Mikui::new()
        .child(Avatar::new("CN").image(Image::from_texture(TextureHandle(1), 32, 32)))
        .child(Avatar::new("JD"))
        .child(Image::from_texture(TextureHandle(2), 32, 32));
    Owner::new(WgpuApp::with_app_tree(
        core,
        WgpuRendererRegistry::with_defaults(),
    ))
    .unwrap()
}

#[test]
fn avatars_publish_a_single_named_leaf_each_without_actions() {
    use mikui_runtime::AccessRole;

    let mut owner = avatar_fixture();
    let snapshot = frame(&mut owner);
    // The standalone image remains outside the retained projection.
    assert_eq!(
        snapshot
            .iter()
            .filter(|n| n.role == AccessRole::Image)
            .count(),
        1
    );
    for (name, role) in [("CN", AccessRole::Image), ("JD", AccessRole::StaticText)] {
        let mut matches = snapshot
            .iter()
            .filter(|node| node.name.as_deref() == Some(name));
        let leaf = matches.next().unwrap();
        assert!(matches.next().is_none());
        assert_eq!(leaf.role, role);
        assert!(leaf.children.is_empty());
        assert!(!leaf.focusable);
        assert!(leaf.actions.is_empty());
        let bounds = leaf.bounds.unwrap();
        assert!(bounds.size.width > 0.0 && bounds.size.height > 0.0);
    }
    assert!(generation(&owner).is_empty());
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
    let walk = &owner.published.as_ref().unwrap().walk;
    assert_eq!(
        SIZE.node_bounds(walk, initial.get(id).unwrap()),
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

#[test]
fn retained_accessibility_press_toggles_sidebar() {
    use mikui_core::components::View;
    let app = crate::Mikui::new()
        .unwrap()
        .with_sidebar(
            crate::sidebar::WgpuSidebar::new("Navigation", View::new(), View::new())
                .default_open(false),
        )
        .into_app();
    let mut owner = Owner::new(app).unwrap();
    let snapshot = frame(&mut owner);
    let id = find(&snapshot, "Show sidebar");
    let target = provider(&owner, id);
    let open = || owner.app.borrow().sidebar.as_ref().unwrap().is_open();
    let before = open();
    assert!(owner
        .inbox
        .lock()
        .unwrap()
        .enqueue(&generation(&owner), target, NativeAction::Press));
    frame(&mut owner);
    frame(&mut owner);
    let after = owner.app.borrow().sidebar.as_ref().unwrap().is_open();
    let trigger = owner.app.borrow().sidebar.as_ref().unwrap().trigger;
    assert!(owner.app.borrow_mut().activate_sidebar(trigger));
    assert_ne!(
        owner.app.borrow().sidebar.as_ref().unwrap().is_open(),
        after
    );
    assert_ne!(before, after, "retained Press must toggle too");
}

#[derive(Clone, Copy, Debug)]
enum Via {
    Press,
    Enter,
    Click,
}

/// Focus the named button as a keyboard user would, then activate it by
/// the given route. Returns the activated node.
fn activate(owner: &mut Owner, name: &str, via: Via) -> NodeId {
    activate_at(owner, SIZE, name, None, via)
}

/// Like [`activate`] at `size`. With a `holder`, that button keeps keyboard
/// focus before a Press or a click; Enter still starts on the target.
fn activate_at(
    owner: &mut Owner,
    size: Surface,
    name: &str,
    holder: Option<&str>,
    via: Via,
) -> NodeId {
    let snapshot = frame_at(owner, size);
    let native = find(&snapshot, name);
    let source = snapshot.get(native).unwrap().source.unwrap();
    let focus = match (via, holder) {
        (Via::Press | Via::Click, Some(holder)) => snapshot
            .get(find(&snapshot, holder))
            .unwrap()
            .source
            .unwrap(),
        _ => source,
    };
    owner.app.borrow_mut().set_focused_node(Some(focus));
    frame_at(owner, size);
    match via {
        Via::Press => {
            let target = provider(owner, native);
            assert!(owner.inbox.lock().unwrap().enqueue(
                &generation(owner),
                target,
                NativeAction::Press
            ));
            frame_at(owner, size);
        }
        Via::Enter => {
            let enter = crate::platform::PhysicalKey::Code(crate::platform::KeyCode::Enter);
            let mut app = owner.app.borrow_mut();
            assert_eq!(
                app.route_activation_key(enter, true, false, false),
                Some(true)
            );
            assert_eq!(
                app.route_activation_key(enter, false, false, false),
                Some(true)
            );
        }
        Via::Click => {
            let mut app = owner.app.borrow_mut();
            let hit = app
                .hit_tests
                .iter()
                .find(|hit| hit.node == source)
                .unwrap()
                .clone();
            let point = crate::types::Point::new(
                hit.rect.origin.x + hit.rect.size.width / 2.0,
                hit.rect.origin.y + hit.rect.size.height / 2.0,
            );
            app.handle_mouse_press(point, std::time::Instant::now());
            assert!(app.handle_mouse_release(point));
        }
    }
    frame_at(owner, size);
    frame_at(owner, size);
    source
}

fn sidebar_owner() -> Owner {
    use mikui_core::components::View;
    let app = crate::Mikui::new()
        .unwrap()
        .with_sidebar(
            crate::sidebar::WgpuSidebar::new("Navigation", View::new(), View::new())
                .default_open(false),
        )
        .into_app();
    Owner::new(app).unwrap()
}

#[test]
fn press_enter_and_click_leave_the_sidebar_in_the_same_state_with_the_same_focus() {
    let mut seen = Vec::new();
    for via in [Via::Press, Via::Enter, Via::Click] {
        let mut owner = sidebar_owner();
        activate(&mut owner, "Show sidebar", via);
        let app = owner.app.borrow();
        seen.push((app.sidebar.as_ref().unwrap().is_open(), app.focused_node));
    }
    assert!(
        seen[0].0,
        "{seen:?}: activating the trigger opens the sidebar"
    );
    assert!(seen.iter().all(|state| *state == seen[0]), "{seen:?}");
}

#[test]
fn press_enter_and_click_on_a_desktop_sidebar_trigger_focus_it_even_when_another_button_held_focus()
{
    use mikui_core::components::{Button, View};
    const DESKTOP: Surface = Surface {
        width: 2400,
        height: 1200,
        dpi_scale: 2.0,
    };
    let mut seen = Vec::new();
    for via in [Via::Press, Via::Enter, Via::Click] {
        let app = crate::Mikui::new()
            .unwrap()
            .with_sidebar(
                crate::sidebar::WgpuSidebar::new(
                    "Navigation",
                    View::new(),
                    View::new().child(Button::new("Other").on_press(|| {})),
                )
                .default_open(false),
            )
            .into_app();
        let mut owner = Owner::new(app).unwrap();
        let trigger = activate_at(&mut owner, DESKTOP, "Show sidebar", Some("Other"), via);
        let app = owner.app.borrow();
        let sidebar = app.sidebar.as_ref().unwrap();
        assert!(!sidebar.is_modal(), "{via:?}: a desktop sidebar is inline");
        assert_eq!(
            app.focused_node,
            Some(trigger),
            "{via:?} must leave focus on the trigger"
        );
        seen.push((sidebar.is_open(), app.focused_node));
    }
    assert!(
        seen[0].0,
        "{seen:?}: activating the trigger opens the sidebar"
    );
    assert!(seen.iter().all(|state| *state == seen[0]), "{seen:?}");
}

#[test]
fn a_press_whose_handler_replaces_the_tree_does_not_act_on_the_new_tree() {
    use mikui_core::components::{alert_dialog, AlertDialog};
    fn trigger_of(tree: &AppTree) -> NodeId {
        tree.nodes()
            .find(|n| matches!(&n.kind, NodeKind::Custom { type_name, .. } if type_name == "alert_dialog_trigger"))
            .unwrap()
            .id
    }
    let shared: Rc<RefCell<Option<Rc<RefCell<Mikui>>>>> = Rc::default();
    let slot = shared.clone();
    let core = Mikui::new().child(AlertDialog::new("Delete").on_action(move || {
        // Replace the view with another, already open, dialog.
        let mut next = Mikui::new().child(AlertDialog::new("Delete"));
        let trigger = trigger_of(next.tree());
        assert!(alert_dialog::open_alert_dialog(next.tree_mut(), trigger));
        *slot.borrow().as_ref().unwrap().borrow_mut() = next;
    }));
    let app = WgpuApp::with_app_tree(core, WgpuRendererRegistry::with_defaults());
    let mut owner = Owner::new(app).unwrap();
    let core = owner.app.borrow().core().unwrap().clone();
    *shared.borrow_mut() = Some(core.clone());
    frame(&mut owner);
    let trigger = trigger_of(core.borrow().tree());
    assert!(owner.app.borrow_mut().open_alert_dialog_if_trigger(trigger));
    let snapshot = frame(&mut owner);
    let action = alert_dialog::action_button_id(core.borrow().tree(), trigger).unwrap();
    let native = snapshot
        .iter()
        .find(|node| node.source == Some(action))
        .unwrap()
        .id;
    let before = core.borrow().tree().identity();
    assert!(owner.inbox.lock().unwrap().enqueue(
        &generation(&owner),
        provider(&owner, native),
        NativeAction::Press
    ));
    frame(&mut owner);
    frame(&mut owner);
    let tree = core.borrow();
    let tree = tree.tree();
    assert!(!before.ptr_eq(&tree.identity()), "the handler ran");
    let replaced = trigger_of(tree);
    assert_eq!(
        alert_dialog::action_button_id(tree, replaced),
        Some(action),
        "the old id names the new dialog's action"
    );
    assert!(
        alert_dialog::is_alert_dialog_open(tree, replaced),
        "the old press must not close the new dialog"
    );
}

#[test]
fn press_enter_and_click_on_an_alert_dialog_cancel_close_it_and_focus_the_trigger_alike() {
    use mikui_core::components::{alert_dialog, AlertDialog};
    let mut seen = Vec::new();
    for via in [Via::Press, Via::Enter, Via::Click] {
        let core = Mikui::new().child(AlertDialog::new("Delete"));
        let app = WgpuApp::with_app_tree(core, WgpuRendererRegistry::with_defaults());
        let mut owner = Owner::new(app).unwrap();
        frame(&mut owner);
        let (core, trigger) = {
            let app = owner.app.borrow();
            let core = app.core().unwrap().clone();
            let trigger = core
                .borrow()
                .tree()
                .nodes()
                .find(|n| matches!(&n.kind, NodeKind::Custom { type_name, .. } if type_name == "alert_dialog_trigger"))
                .unwrap()
                .id;
            (core, trigger)
        };
        assert!(owner.app.borrow_mut().open_alert_dialog_if_trigger(trigger));
        activate(&mut owner, "Cancel", via);
        let open = alert_dialog::is_alert_dialog_open(core.borrow().tree(), trigger);
        let focus = owner.app.borrow().focused_node;
        assert!(!open, "{via:?} must close the dialog");
        assert_eq!(focus, Some(trigger), "{via:?} must refocus the trigger");
        seen.push((open, focus));
    }
    assert!(seen.iter().all(|state| *state == seen[0]), "{seen:?}");
}

#[test]
fn press_enter_and_click_on_a_menu_item_run_it_once_close_the_menu_and_focus_the_trigger_alike() {
    use mikui_core::components::context_menu::{is_context_menu_open, open_context_menu};
    use mikui_core::components::ContextMenu;
    let mut seen = Vec::new();
    for via in [Via::Press, Via::Enter, Via::Click] {
        let calls = Rc::new(Cell::new(0));
        let count = calls.clone();
        let core = Mikui::new().child(
            ContextMenu::new("Open menu")
                .item("Copy")
                .on_select(move |_| count.set(count.get() + 1)),
        );
        let app = WgpuApp::with_app_tree(core, WgpuRendererRegistry::with_defaults());
        let mut owner = Owner::new(app).unwrap();
        frame(&mut owner);
        let (core, trigger) = {
            let app = owner.app.borrow();
            let core = app.core().unwrap().clone();
            let trigger = core
                .borrow()
                .tree()
                .nodes()
                .find(|n| matches!(&n.kind, NodeKind::Custom { type_name, .. } if type_name == "context_menu_trigger"))
                .unwrap()
                .id;
            (core, trigger)
        };
        assert!(open_context_menu(core.borrow_mut().tree_mut(), trigger));
        activate(&mut owner, "Copy", via);
        let open = is_context_menu_open(core.borrow().tree(), trigger);
        let focus = owner.app.borrow().focused_node;
        assert_eq!(calls.get(), 1, "{via:?} runs the item exactly once");
        assert!(!open, "{via:?} must close the menu");
        assert_eq!(focus, Some(trigger), "{via:?} must refocus the trigger");
        seen.push((open, calls.get(), focus));
    }
    assert!(seen.iter().all(|state| *state == seen[0]), "{seen:?}");
}

#[test]
fn a_press_on_an_unfocused_button_whose_handler_focuses_a_text_field_leaves_it_focused_like_a_click(
) {
    use mikui_core::components::{Button, TextField};
    fn field_of(tree: &AppTree) -> NodeId {
        tree.nodes()
            .find(|n| matches!(n.kind, NodeKind::TextField(_)))
            .unwrap()
            .id
    }
    let mut seen = Vec::new();
    for via in [Via::Press, Via::Click] {
        let shared: Rc<RefCell<Option<Rc<RefCell<Mikui>>>>> = Rc::default();
        let slot = shared.clone();
        let core = Mikui::new()
            .child(TextField::new("").placeholder("Name"))
            .child(Button::new("Other").on_press(|| {}))
            .child(Button::new("Edit").on_press(move || {
                let core = slot.borrow().as_ref().unwrap().clone();
                let mut core = core.borrow_mut();
                let field = field_of(core.tree());
                assert!(core.tree_mut().focus_text_field(field));
            }));
        let app = WgpuApp::with_app_tree(core, WgpuRendererRegistry::with_defaults());
        let mut owner = Owner::new(app).unwrap();
        let core = owner.app.borrow().core().unwrap().clone();
        *shared.borrow_mut() = Some(core.clone());
        activate_at(&mut owner, SIZE, "Edit", Some("Other"), via);
        let field = field_of(core.borrow().tree());
        let editing = core.borrow().tree().focused_text_field();
        assert_eq!(editing, Some(field), "{via:?} must keep the field focused");
        seen.push((editing, owner.app.borrow().focused_node));
    }
    assert!(seen.iter().all(|state| *state == seen[0]), "{seen:?}");
}

#[test]
fn a_menu_item_click_whose_handler_replaces_the_tree_focuses_no_trigger_in_the_new_tree() {
    use mikui_core::components::context_menu::open_context_menu;
    use mikui_core::components::ContextMenu;
    fn trigger_of(tree: &AppTree) -> NodeId {
        tree.nodes()
            .find(|n| matches!(&n.kind, NodeKind::Custom { type_name, .. } if type_name == "context_menu_trigger"))
            .unwrap()
            .id
    }
    let shared: Rc<RefCell<Option<Rc<RefCell<Mikui>>>>> = Rc::default();
    let slot = shared.clone();
    let core = Mikui::new().child(ContextMenu::new("Open menu").item("Copy").on_select(
        move |_| {
            // Replace the view with another menu: the old ids name its nodes.
            let next = Mikui::new().child(ContextMenu::new("Open menu").item("Copy"));
            *slot.borrow().as_ref().unwrap().borrow_mut() = next;
        },
    ));
    let app = WgpuApp::with_app_tree(core, WgpuRendererRegistry::with_defaults());
    let mut owner = Owner::new(app).unwrap();
    let core = owner.app.borrow().core().unwrap().clone();
    *shared.borrow_mut() = Some(core.clone());
    frame(&mut owner);
    let trigger = trigger_of(core.borrow().tree());
    assert!(open_context_menu(core.borrow_mut().tree_mut(), trigger));
    let snapshot = frame(&mut owner);
    let item = snapshot
        .get(find(&snapshot, "Copy"))
        .unwrap()
        .source
        .unwrap();
    let before = core.borrow().tree().identity();
    // Read focus right after the release: a later frame may drop a focus
    // id the new tree does not offer, which would hide the stale restore.
    let focus = {
        let mut app = owner.app.borrow_mut();
        let hit = app
            .hit_tests
            .iter()
            .find(|hit| hit.node == item)
            .unwrap()
            .clone();
        let point = crate::types::Point::new(
            hit.rect.origin.x + hit.rect.size.width / 2.0,
            hit.rect.origin.y + hit.rect.size.height / 2.0,
        );
        app.handle_mouse_press(point, std::time::Instant::now());
        assert!(app.handle_mouse_release(point));
        app.focused_node
    };
    let tree = core.borrow();
    let tree = tree.tree();
    assert!(!before.ptr_eq(&tree.identity()), "the handler ran");
    let replaced = trigger_of(tree);
    assert_eq!(replaced, trigger, "the old id names the new menu's trigger");
    assert_ne!(
        focus,
        Some(replaced),
        "the click must not focus a trigger in the new tree"
    );
}

/// The mappings place an element from its own bounds, scaled to the surface,
/// and no element can make that panic.
#[test]
fn projected_bounds_follow_the_surface_and_the_zoom() {
    let (mut owner, _, _) = fixture();
    let (bounds, window) = owner
        .turn(
            SIZE,
            || {},
            |_| {},
            |_| true,
            |snapshot, walk, _, _| {
                let button = snapshot.get(find(snapshot, "Run")).unwrap();
                let mut unbounded = button.clone();
                unbounded.bounds = None;
                assert_eq!(SIZE.node_bounds(walk, &unbounded), [0.; 4]);
                let window = snapshot.get(NativeNodeId::WINDOW).unwrap();
                (
                    SIZE.node_bounds(walk, button),
                    SIZE.node_bounds(walk, window),
                )
            },
        )
        .unwrap();
    // UI zoom 1.25 at a scale of 2.
    assert_eq!(bounds, [0., 60., 400., 150.]);
    assert_eq!(window, [0., 0., 800., 480.]);
}

#[test]
fn a_combobox_stays_one_element_while_its_view_runs_again() {
    use mikui_core::components::{Combobox, Text};
    let view = |sibling| {
        Mikui::new()
            .child(Combobox::new("Framework").item("Astro"))
            .child(Text::new(sibling))
    };
    let app = WgpuApp::with_app_tree(view("One"), WgpuRendererRegistry::with_defaults());
    let mut owner = Owner::new(app).unwrap();
    frame(&mut owner);
    assert!(owner.app.borrow_mut().apply_tab_press(false));
    let editors = |snapshot: &NativeSnapshot| -> Vec<_> {
        let roles = [
            mikui_runtime::AccessRole::ComboBox,
            mikui_runtime::AccessRole::TextField,
        ];
        let found = snapshot.iter().filter(|node| roles.contains(&node.role));
        found.map(|node| (node.id, node.source)).collect()
    };
    let before = frame(&mut owner);
    let editor = editors(&before);
    assert_eq!(editor.len(), 1);
    assert_eq!(before.focus, editor[0].0);
    let core = owner.app.borrow().core().unwrap().clone();
    for sibling in ["Two", "Two"] {
        let (next, _) = view(sibling).into_parts();
        let mut retired = mikui_runtime::tree::Retired::default();
        {
            let mut core = core.borrow_mut();
            let tree = core.tree_mut();
            let (root, next_root) = (tree.root(), next.root());
            mikui_runtime::reconcile::reconcile(tree, root, next, next_root, &mut retired).unwrap();
        }
        drop(retired);
        let after = frame(&mut owner);
        assert_eq!(editors(&after), editor);
        assert_eq!(after.focus, editor[0].0);
    }
}

#[test]
fn a_named_scroll_area_is_one_node_and_its_bars_are_none() {
    use mikui_core::components::{ScrollArea, Text};
    let nodes = |label: &str| {
        let mut area = ScrollArea::new()
            .class("h-48 w-48")
            .horizontal_scrollbar()
            .label(label);
        for index in 0..30 {
            area = area.child(Text::new(format!("Line {index}")));
        }
        let app = WgpuApp::with_app_tree(
            Mikui::new().child(area),
            WgpuRendererRegistry::with_defaults(),
        );
        let snapshot = frame(&mut Owner::new(app).unwrap());
        snapshot
            .iter()
            .map(|node| (node.role, node.name.clone()))
            .collect::<Vec<_>>()
    };
    let (unnamed, named) = (nodes(""), nodes("Release notes"));
    assert_eq!(named.len(), unnamed.len());
    let area = |name: Option<&str>| {
        (
            mikui_runtime::AccessRole::ScrollView,
            name.map(String::from),
        )
    };
    let areas = |nodes: &[(mikui_runtime::AccessRole, Option<String>)]| {
        nodes
            .iter()
            .filter(|node| node.0 == mikui_runtime::AccessRole::ScrollView)
            .cloned()
            .collect::<Vec<_>>()
    };
    assert_eq!(areas(&unnamed), [area(None)]);
    assert_eq!(areas(&named), [area(Some("Release notes"))]);
}

#[test]
fn a_tables_caption_names_a_group_the_hosts_keep() {
    use mikui_core::components::{Table, TableCell, TableRow};

    let row = || TableRow::new().cell(TableCell::text("Ada"));
    let core = Mikui::new()
        .child(Table::new().caption("Invoices").row(row()))
        .child(Table::new().row(row()));
    let app = WgpuApp::with_app_tree(core, WgpuRendererRegistry::with_defaults());
    let mut owner = Owner::new(app).unwrap();
    let snapshot = frame(&mut owner);
    let details = &owner.published.as_ref().unwrap().providers.details;
    let tables: Vec<_> = snapshot
        .iter()
        .filter(|node| node.role == mikui_runtime::AccessRole::Table)
        .map(|node| {
            let element = elements::element(&snapshot, details, node);
            (node.name.as_deref(), element.control)
        })
        .collect();
    // The unnamed table stays left out.
    assert_eq!(tables, [(Some("Invoices"), elements::Control::Group)]);
    let named = find(&snapshot, "Invoices");
    let texts: Vec<_> = snapshot
        .iter()
        .filter(|node| node.role == mikui_runtime::AccessRole::StaticText)
        .map(|node| (node.name.as_deref(), node.parent == Some(named)))
        .collect();
    assert_eq!(texts, [(Some("Ada"), true), (Some("Ada"), false)]);
}
