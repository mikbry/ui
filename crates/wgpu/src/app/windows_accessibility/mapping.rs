use super::{NativeAction, NativeNodeId, NativeSnapshot, Surface, WalkSnapshot};
use accesskit::{Action, Live, Node, NodeId, Rect, Role, Tree, TreeId, TreeUpdate};
use mikui_runtime::{AccessRole, NodeId as SourceId};

pub(super) fn update(
    snapshot: &NativeSnapshot,
    walk: &WalkSnapshot,
    surface: Surface,
    live: Option<SourceId>,
) -> TreeUpdate {
    let mut nodes = Vec::new();
    for projected in snapshot.iter() {
        let role = match projected.role {
            AccessRole::Window => Role::Window,
            AccessRole::StaticText => Role::Label,
            AccessRole::Button => Role::Button,
            AccessRole::Generic | AccessRole::ScrollView | AccessRole::Group => Role::Group,
            _ => Role::GenericContainer,
        };
        let mut node = Node::new(role);
        // UIA takes the window title from the HWND. A Label's accessible
        // name comes from its value in the locked Windows adapter.
        if let Some(name) = &projected.name {
            if role == Role::Label {
                node.set_value(name.as_str());
                if projected.source == live {
                    node.set_live(Live::Polite);
                }
            } else if role != Role::Window {
                node.set_label(name.as_str());
            }
        }
        if let Some(help) = &projected.description {
            node.set_description(help.as_str());
        }
        if projected.disabled {
            node.set_disabled();
        }
        for action in &projected.actions {
            node.add_action(match action {
                NativeAction::Focus => Action::Focus,
                NativeAction::Press => Action::Click,
            });
        }
        let [x0, y0, x1, y1] = surface.bounds(walk, projected.source);
        node.set_bounds(Rect { x0, y0, x1, y1 });
        for child in &projected.children {
            node.push_child(NodeId(child.value()));
        }
        nodes.push((NodeId(projected.id.value()), node));
    }
    TreeUpdate {
        nodes,
        tree: Some(Tree::new(NodeId(NativeNodeId::WINDOW.value()))),
        tree_id: TreeId::ROOT,
        focus: NodeId(snapshot.focus.value()),
    }
}

pub(super) fn empty() -> TreeUpdate {
    let root = NodeId(NativeNodeId::WINDOW.value());
    TreeUpdate {
        nodes: vec![(root, Node::new(Role::Window))],
        tree: Some(Tree::new(root)),
        tree_id: TreeId::ROOT,
        focus: root,
    }
}
