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
            |snapshot, _, _| snapshot.clone(),
        )
        .unwrap();
    owner.inbox.lock().unwrap().live = true;
    result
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
    std::thread::spawn(move || {
        assert!(inbox.lock().unwrap().enqueue((button, NativeAction::Focus)));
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
        |snapshot, _, _| snapshot.focus,
    );
    assert!(focused.get());
    assert_eq!(focus, Some(button));
    owner.inbox.lock().unwrap().live = true;
    assert!(owner
        .inbox
        .lock()
        .unwrap()
        .enqueue((button, NativeAction::Press)));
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
    let request = (button, NativeAction::Press);
    assert!(owner
        .turn(
            SIZE,
            || {},
            |_| set("hidden"),
            |_| {
                assert!(!inbox.lock().unwrap().enqueue(request));
                false
            },
            |_, _, _| ()
        )
        .is_none());
    assert!(!inbox.lock().unwrap().enqueue(request));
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
            |_, _, _| ()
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
                |snapshot, walk, _| {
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
    let request = (button, NativeAction::Press);
    let inbox = owner.inbox.clone();
    let core = owner.app.borrow().core().unwrap().clone();
    assert!(inbox.lock().unwrap().enqueue(request));
    core.borrow_mut()
        .tree_mut()
        .set_button_state(source, "Run", true);
    assert!(frame(&mut owner).get(button).unwrap().actions.is_empty());
    core.borrow_mut()
        .tree_mut()
        .set_button_state(source, "Run", false);
    frame(&mut owner);
    assert!(inbox.lock().unwrap().enqueue(request));
    let action = owner.published.as_ref().unwrap().presses[&source];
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
    assert!(inbox
        .lock()
        .unwrap()
        .enqueue((returned, NativeAction::Press)));
    drop(owner);
    assert!(!inbox.lock().unwrap().enqueue(request));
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
            |snapshot, walk, _| {
                let status = snapshot.get(find(snapshot, "Status")).unwrap().source;
                mapping::update(snapshot, walk, SIZE, status)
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
}
