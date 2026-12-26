//! What a Windows/Linux owner snapshot must hold of the shared tree (#1339).

use mikui_a11y::native::{NativeAction, NativeNode, NativeNodeId, NativeSnapshot};
use mikui_a11y::{AccessNode, AccessTarget, AccessTree};
use mikui_runtime::{AccessRole, NodeId};

fn find(snapshot: &NativeSnapshot, target: AccessTarget) -> Option<&NativeNode> {
    snapshot.iter().find(|node| match target {
        AccessTarget::Part(part) => snapshot.part(node.id) == Some(part),
        AccessTarget::Node(id) => snapshot.part(node.id).is_none() && node.source == Some(id),
    })
}

pub(in crate::app) fn is_of_an_overlay(
    access: &AccessTree,
    target: AccessTarget,
    node: &AccessNode,
) -> bool {
    let above: Vec<_> = std::iter::successors(access.parent_of(target), |&t| access.parent_of(t))
        .filter_map(|t| access.node(t))
        .map(|node| node.role)
        .collect();
    // The text inside a control belongs to the control, not to an overlay.
    if above
        .iter()
        .any(|role| matches!(role, AccessRole::Button | AccessRole::Link))
    {
        return false;
    }
    let panel = |role: &AccessRole| {
        matches!(
            role,
            AccessRole::Dialog | AccessRole::AlertDialog | AccessRole::Menu
        )
    };
    matches!(target, AccessTarget::Part(_))
        || access.expanded(target).is_some()
        || panel(&node.role)
        || matches!(
            node.role,
            AccessRole::MenuBar
                | AccessRole::MenuItem
                | AccessRole::MenuItemCheckbox(_)
                | AccessRole::MenuItemRadio(_)
                | AccessRole::ListBox
                | AccessRole::ListBoxOption(_)
                | AccessRole::ComboBox
                | AccessRole::Tooltip
                | AccessRole::Status
                | AccessRole::Alert
        )
        || above.iter().any(panel)
            && matches!(
                node.role,
                AccessRole::StaticText | AccessRole::Heading(_) | AccessRole::Button
            )
}

/// What these hosts have no element for: page controls without a mapping, the
/// text of a control that is named by it, the boxes that lay a menu out and
/// wrappers that say nothing.
pub(in crate::app) fn may_be_absent(
    access: &AccessTree,
    target: AccessTarget,
    node: &AccessNode,
) -> bool {
    let above = |want: &[AccessRole]| {
        std::iter::successors(access.parent_of(target), |&t| access.parent_of(t))
            .filter_map(|t| access.node(t))
            .any(|node| want.contains(&node.role))
    };
    above(&[AccessRole::Button, AccessRole::Link])
        || matches!(
            node.role,
            AccessRole::Generic | AccessRole::Group | AccessRole::ScrollView
        ) && above(&[AccessRole::Menu, AccessRole::MenuBar])
        || node.role == AccessRole::Generic && node.name.is_none()
        || matches!(
            node.role,
            AccessRole::TextField
                | AccessRole::Checkbox(_)
                | AccessRole::Slider
                | AccessRole::Radio(_)
                | AccessRole::ToggleButton(_)
                | AccessRole::Table
                | AccessRole::RowGroup
                | AccessRole::Row
                | AccessRole::ColumnHeader
                | AccessRole::RowHeader
                | AccessRole::Cell
        )
}

/// Every element of an overlay or of a panel with something painted is
/// published where the shared tree has it, nothing points at what is not
/// published, and no popup is offered a press.
pub(super) fn assert_published(
    name: &str,
    access: &AccessTree,
    focused: Option<NodeId>,
    snapshot: &NativeSnapshot,
) {
    let panels: Vec<_> = access
        .targets()
        .filter_map(|(target, _)| access.controls(target))
        .collect();
    for (target, node) in access.targets() {
        // The bounds of the rest of the page are its layout boxes, which do
        // not say what shows.
        let in_a_panel = std::iter::successors(Some(target), |&t| access.parent_of(t))
            .any(|t| panels.contains(&t));
        if !(in_a_panel || is_of_an_overlay(access, target, node))
            || node.bounds.size.width <= 0.
            || node.bounds.size.height <= 0.
        {
            continue;
        }
        let Some(found) = find(snapshot, target) else {
            assert!(
                may_be_absent(access, target, node),
                "{name}: {:?} {:?} is absent",
                node.role,
                node.name
            );
            continue;
        };
        assert_eq!(found.role, node.role, "{name}");
        assert_eq!(found.name, node.name, "{name}");
        assert_eq!(found.bounds, Some(node.bounds), "{name}: {:?}", node.name);
    }
    for node in snapshot.iter() {
        for link in [
            snapshot.controls(node.id),
            snapshot.active(node.id),
            snapshot.described_by(node.id),
        ]
        .into_iter()
        .flatten()
        .chain(node.children.iter().copied())
        {
            assert!(snapshot.get(link).is_some(), "{name}: a dangling link");
        }
        if matches!(
            node.role,
            AccessRole::Menu
                | AccessRole::MenuBar
                | AccessRole::ListBox
                | AccessRole::Dialog
                | AccessRole::AlertDialog
        ) {
            assert!(!node.actions.contains(&NativeAction::Press), "{name}");
        }
        if node.role == AccessRole::Tooltip {
            assert!(node.actions.is_empty() && !node.focusable, "{name}");
        }
        // Only an element that holds the report is focusable without Focus.
        assert!(
            node.focusable == node.actions.contains(&NativeAction::Focus)
                || node.focusable && snapshot.focus == node.id,
            "{name}: {:?}",
            node.name
        );
    }
    // The focus is what the shared tree says, where that takes focus.
    let expected = focused.map(AccessTarget::Node).map(|focused| {
        // A Combobox editor keeps the report while it is on screen.
        if access.value(focused).is_some() {
            let shows = access
                .node(focused)
                .is_some_and(|node| node.bounds.size.width > 0. && node.bounds.size.height > 0.);
            if shows {
                return focused;
            }
            return access
                .active(focused)
                .or_else(|| access.controls(focused))
                .unwrap_or(focused);
        }
        if let Some(active) = access.active(focused) {
            return active;
        }
        // A focused menu panel reports the trigger that opened it.
        access
            .node(focused)
            .filter(|node| node.role == AccessRole::Menu)
            .and_then(|_| {
                access
                    .targets()
                    .map(|(target, _)| target)
                    .find(|&target| access.controls(target) == Some(focused))
            })
            .unwrap_or(focused)
    });
    let takes_focus = expected
        .and_then(|target| find(snapshot, target))
        .filter(|node| node.focusable);
    match takes_focus {
        Some(node) => assert_eq!(snapshot.focus, node.id, "{name}: focus"),
        // Else the window, or a published element that holds what has it.
        None if snapshot.focus != NativeNodeId::WINDOW => {
            let reported = snapshot.get(snapshot.focus).expect("the focused element");
            let holds = std::iter::successors(expected, |&t| access.parent_of(t))
                .any(|t| find(snapshot, t).is_some_and(|node| node.id == reported.id));
            assert!(holds, "{name}: focus on {:?}", reported.name);
        }
        None => {}
    }
}
