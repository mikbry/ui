//! Form ownership, implicit activation and first-invalid-field ordering.
//! Hosts supply the constraint check for each native editing mode.

use mikui_runtime::{ActionId, AppTree, NodeId, NodeKind, TextFieldProps};

#[derive(Clone, Copy, PartialEq)]
pub enum Role {
    Scope(Option<ActionId>),
    Submit,
}

pub fn role(tree: &AppTree, id: NodeId) -> Option<Role> {
    tree.binding::<Role>(id).copied()
}

fn owner(tree: &AppTree, target: NodeId) -> Option<NodeId> {
    std::iter::successors(tree.get(target)?.parent, |id| tree.get(*id)?.parent)
        .find(|&id| matches!(role(tree, id), Some(Role::Scope(_))))
}

fn members(tree: &AppTree, root: NodeId) -> impl Iterator<Item = NodeId> + '_ {
    let mut pending = vec![root];
    std::iter::from_fn(move || {
        while let Some(id) = pending.pop() {
            if id != root && matches!(role(tree, id), Some(Role::Scope(_))) {
                continue;
            }
            pending.extend(tree.get(id)?.children.iter().rev().copied());
            return Some(id);
        }
        None
    })
}

/// Enter in an editor activates the first submit button, unless disabled.
pub fn implicit(tree: &AppTree, editor: NodeId) -> Option<NodeId> {
    if !matches!(&tree.get(editor)?.kind,NodeKind::TextField(p) if !p.disabled) {
        return None;
    }
    let id =
        members(tree, owner(tree, editor)?).find(|&id| role(tree, id) == Some(Role::Submit))?;
    enabled(tree, id).then_some(id)
}

fn enabled(tree: &AppTree, id: NodeId) -> bool {
    matches!(tree.get(id).map(|n| &n.kind), Some(NodeKind::Button(props)) if !props.disabled)
        && !tree.inherits_disabled(id)
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Submission {
    Focus(NodeId),
    Valid(Option<ActionId>),
}

pub fn submit(
    tree: &AppTree,
    button: NodeId,
    mut valid: impl FnMut(NodeId, &TextFieldProps) -> bool,
) -> Option<Submission> {
    if role(tree, button) != Some(Role::Submit) || !enabled(tree, button) {
        return None;
    }
    let scope = owner(tree, button)?;
    let Role::Scope(action) = role(tree, scope)? else {
        return None;
    };
    for id in members(tree, scope) {
        if let NodeKind::TextField(field) = &tree.get(id)?.kind {
            if !field.disabled
                && !tree.inherits_disabled(id)
                && !tree
                    .get(id)?
                    .class
                    .raw()
                    .split_whitespace()
                    .any(|token| token == "readonly")
                && !valid(id, field)
            {
                return Some(Submission::Focus(id));
            }
        }
    }
    Some(Submission::Valid(action))
}
