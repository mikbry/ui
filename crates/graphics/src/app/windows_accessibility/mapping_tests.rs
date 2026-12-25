use super::super::retained_accessibility::tests::{
    avatar_fixture, find, fixture, generation, heading_fixture, SIZE,
};
use super::*;
use mikui_runtime::ButtonVariant;

#[test]
fn avatar_images_and_fallbacks_are_named_without_actions() {
    use accesskit::{Action, Role};
    let mut owner = avatar_fixture();
    let update = owner
        .turn(
            SIZE,
            || {},
            |_| {},
            |_| true,
            |snapshot, walk, _, providers| mapping::update(snapshot, walk, SIZE, None, providers),
        )
        .unwrap();
    for (name, role) in [("CN", Role::Image), ("JD", Role::Label)] {
        let (_, leaf) = update.nodes.iter().find(|(_, n)| n.role() == role).unwrap();
        let alternative = if role == Role::Label {
            leaf.value()
        } else {
            leaf.label()
        };
        assert_eq!(alternative, Some(name));
        assert_eq!(leaf.level(), None);
        assert!(!leaf.supports_action(Action::Focus));
        assert!(!leaf.supports_action(Action::Click));
    }
}

#[test]
fn headings_keep_their_level_and_name_without_button_actions() {
    use accesskit::{Action, Live, Role};
    let (mut owner, title) = heading_fixture();
    let update = owner
        .turn(
            SIZE,
            || {},
            |_| {},
            |_| true,
            |snapshot, walk, _, providers| {
                mapping::update(snapshot, walk, SIZE, Some(title), providers)
            },
        )
        .unwrap();
    let (_, heading) = update
        .nodes
        .iter()
        .find(|(_, n)| n.role() == Role::Heading)
        .unwrap();
    assert_eq!(heading.label(), Some("Été"));
    assert_eq!(heading.level(), Some(4));
    assert_eq!(heading.live(), Some(Live::Polite));
    assert!(!heading.supports_action(Action::Focus));
    assert!(!heading.supports_action(Action::Click));
}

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
fn every_overlay_form_maps_to_readable_fallback_roles() {
    use crate::app::overlay_accessibility_tests::contract::clips::step::panels::hosts::each_overlay;
    use accesskit::Role;
    use mikui_runtime::AccessRole;

    each_overlay(|name, mut owner, surface| {
        owner
            .turn(
                surface,
                || {},
                |_| {},
                |_| true,
                |snapshot, walk, _, providers| {
                    let update = mapping::update(snapshot, walk, surface, None, providers);
                    assert_eq!(update.nodes.len(), snapshot.iter().count(), "{name}");
                    for ((_, node), projected) in update.nodes.iter().zip(snapshot.iter()) {
                        assert_ne!(node.role(), Role::GenericContainer, "{name}");
                        let expected = match projected.role {
                            AccessRole::Menu
                            | AccessRole::MenuBar
                            | AccessRole::ListBox
                            | AccessRole::Dialog
                            | AccessRole::AlertDialog
                            | AccessRole::Status
                            | AccessRole::Alert
                            | AccessRole::Navigation => Role::Group,
                            AccessRole::MenuItem
                            | AccessRole::MenuItemCheckbox(_)
                            | AccessRole::MenuItemRadio(_)
                            | AccessRole::ListBoxOption(_)
                            | AccessRole::Tooltip => Role::Label,
                            AccessRole::Button | AccessRole::Link | AccessRole::ComboBox => {
                                Role::Button
                            }
                            _ => continue,
                        };
                        assert_eq!(node.role(), expected, "{name}");
                        assert!(node.live().is_none(), "{name}: nothing announces");
                    }
                },
            )
            .expect("published");
    });
}
