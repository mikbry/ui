use super::super::overlay_accessibility_tests::contract::clips::step::panels::hosts::each_overlay;
use super::super::retained_accessibility::tests::{
    avatar_fixture, find, fixture, generation, heading_fixture, SIZE,
};
use super::*;
use accesskit::{Action, Live, NodeId as Id, Role, Toggled, TreeUpdate};
use mikui_runtime::{AccessRole, ButtonVariant};

#[test]
fn avatar_images_and_fallbacks_are_named_without_actions() {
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
    use accesskit::TreeId;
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

fn mapped(owner: &mut Owner, surface: Surface) -> (NativeSnapshot, TreeUpdate, Vec<u64>) {
    owner
        .turn(
            surface,
            || {},
            |_| {},
            |_| true,
            |snapshot, walk, _, providers| {
                let ids = snapshot
                    .iter()
                    .map(|node| providers.ids[&node.id])
                    .collect();
                let update = mapping::update(snapshot, walk, surface, None, providers);
                (snapshot.clone(), update, ids)
            },
        )
        .expect("published")
}

#[test]
fn every_overlay_form_maps_to_its_own_roles() {
    let mut seen = std::collections::HashSet::new();
    each_overlay(|name, mut owner, surface| {
        let (snapshot, update, _) = mapped(&mut owner, surface);
        assert_eq!(update.nodes.len(), snapshot.iter().count(), "{name}");
        for ((_, node), projected) in update.nodes.iter().zip(snapshot.iter()) {
            assert_ne!(node.role(), Role::GenericContainer, "{name}");
            let expected = match projected.role {
                AccessRole::Menu => Role::Menu,
                AccessRole::MenuBar => Role::MenuBar,
                AccessRole::MenuItem => Role::MenuItem,
                AccessRole::MenuItemCheckbox(_) => Role::MenuItemCheckBox,
                AccessRole::MenuItemRadio(_) => Role::MenuItemRadio,
                AccessRole::ListBox => Role::ListBox,
                AccessRole::ListBoxOption(_) => Role::ListBoxOption,
                AccessRole::ComboBox => Role::ComboBox,
                AccessRole::Dialog => Role::Dialog,
                AccessRole::AlertDialog => Role::AlertDialog,
                AccessRole::Tooltip => Role::Tooltip,
                AccessRole::Status => Role::Status,
                AccessRole::Alert => Role::Alert,
                AccessRole::Navigation => Role::Navigation,
                AccessRole::Link => Role::Link,
                AccessRole::Button => Role::Button,
                _ => continue,
            };
            assert_eq!(node.role(), expected, "{name}");
            seen.insert(format!("{expected:?}"));
            // The name stays readable where the role changed.
            if projected.role != AccessRole::StaticText {
                assert_eq!(node.label(), projected.name.as_deref(), "{name}");
            }
            let live = match projected.role {
                AccessRole::Status => Some(Live::Polite),
                AccessRole::Alert => Some(Live::Assertive),
                _ => None,
            };
            assert_eq!(node.live(), live, "{name}: {:?}", projected.name);
            for action in &projected.actions {
                let action = match action {
                    NativeAction::Focus => Action::Focus,
                    NativeAction::Press => Action::Click,
                };
                assert!(node.supports_action(action), "{name}");
            }
        }
    });
    assert!(seen.len() >= 13, "{seen:?}");
}

#[test]
fn every_overlay_form_maps_its_states_relations_and_highlight() {
    let mut counts = [0; 6];
    each_overlay(|name, mut owner, surface| {
        let (snapshot, update, ids) = mapped(&mut owner, surface);
        let id_of = |native| {
            let at = snapshot.iter().position(|node| node.id == native);
            Id(ids[at.expect("published")])
        };
        for ((_, node), projected) in update.nodes.iter().zip(snapshot.iter()) {
            let native = projected.id;
            assert_eq!(node.is_expanded(), snapshot.expanded(native), "{name}");
            let toggled = match projected.role {
                AccessRole::MenuItemCheckbox(on) | AccessRole::MenuItemRadio(on) => Some(on),
                _ => None,
            };
            assert_eq!(node.toggled(), toggled.map(Toggled::from), "{name}");
            let selected = match projected.role {
                AccessRole::ListBoxOption(chosen) => Some(chosen),
                _ => None,
            };
            assert_eq!(node.is_selected(), selected, "{name}");
            let controls: Vec<_> = snapshot.controls(native).map(id_of).into_iter().collect();
            assert_eq!(node.controls(), controls.as_slice(), "{name}");
            let described: Vec<_> = snapshot
                .described_by(native)
                .map(id_of)
                .into_iter()
                .collect();
            assert_eq!(node.described_by(), described.as_slice(), "{name}");
            let combo = projected.role == AccessRole::ComboBox;
            assert_eq!(
                node.value().is_some() && node.role() != Role::Label,
                combo,
                "{name}"
            );
            assert_eq!(
                node.is_read_only(),
                // A Combobox editor can be written, unless it is disabled.
                combo && (projected.disabled || !node.supports_action(Action::SetTextSelection))
                    || snapshot.range(native).is_some(),
                "{name}"
            );
            // Only an editor keeps the focus while its option is highlighted.
            let highlighted = snapshot
                .active(native)
                .filter(|_| snapshot.value(native).is_some() && snapshot.focus == native);
            assert_eq!(node.active_descendant(), highlighted.map(id_of), "{name}");
            // Collapse is offered only where a press closes.
            if node.supports_action(Action::Collapse) {
                assert_eq!(node.is_expanded(), Some(true), "{name}");
            }
            if node.supports_action(Action::Expand) {
                assert_eq!(node.is_expanded(), Some(false), "{name}");
            }
            for (count, has) in counts.iter_mut().zip([
                node.is_expanded().is_some(),
                node.toggled().is_some(),
                node.is_selected().is_some(),
                !controls.is_empty(),
                !described.is_empty(),
                highlighted.is_some(),
            ]) {
                *count += usize::from(has);
            }
        }
    });
    assert!(counts.iter().all(|&count| count > 0), "{counts:?}");
}

#[test]
fn a_select_and_its_list_map_their_choice() {
    each_overlay(|name, mut owner, surface| {
        if name != "select" {
            return;
        }
        let (_, update, _) = mapped(&mut owner, surface);
        let of = |role| {
            let found = update.nodes.iter().find(|(_, node)| node.role() == role);
            &found.expect("a node").1
        };
        assert_eq!(of(Role::ComboBox).value(), Some("One"));
        assert!(of(Role::ComboBox).supports_action(Action::Collapse));
        let list = of(Role::ListBox);
        assert!(list.is_required() && !list.is_multiselectable());
    });
}

#[test]
fn tabs_map_to_a_tab_list_tabs_and_a_panel() {
    use mikui_core::components::{Mikui, TabItem, Tabs, Text};
    let tabs = Tabs::new()
        .item(TabItem::new("Account").content(Text::new("Your account")))
        .item(TabItem::new("Team").content(Text::new("Your team")));
    let app = crate::app::WgpuApp::with_app_tree(
        Mikui::new().child(tabs),
        crate::WgpuRendererRegistry::with_defaults(),
    );
    let mut owner = super::Owner::new(app).unwrap();
    let tree = owner
        .turn(
            SIZE,
            || {},
            |_| {},
            |_| true,
            |snapshot, walk, _, providers| mapping::update(snapshot, walk, SIZE, None, providers),
        )
        .unwrap();
    let of = |role| {
        tree.nodes
            .iter()
            .filter(move |(_, node)| node.role() == role)
    };
    assert_eq!(of(Role::TabList).count(), 1);
    assert_eq!(of(Role::TabPanel).count(), 1);
    let chosen: Vec<_> = of(Role::Tab).map(|(_, node)| node.is_selected()).collect();
    assert_eq!(chosen, [Some(true), Some(false)]);
}
