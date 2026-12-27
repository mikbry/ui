//! Semantics and initial focus of an anchored, non-modal surface.
use mikui_runtime::{
    view_geometry::OutOfFlow, AccessRole, AccessSemantics, AppTree, NodeId, NodeKind, TextFieldKind,
};

pub(crate) enum Toggle {
    Open,
    Close,
}

/// Resolve a pointer activation or an unmodified keyboard key against the live state.
pub(crate) fn toggle(key: Option<&str>, opened: bool, disabled: bool) -> Option<Toggle> {
    if disabled || key.is_some_and(|key| !matches!(key, "Enter" | " ")) {
        return None;
    }
    Some(if opened { Toggle::Close } else { Toggle::Open })
}

/// The initial values of ordinary text fields in a surface that opts into reset.
#[derive(Clone, PartialEq)]
pub(crate) struct EditorDefaults(Vec<(NodeId, String)>);

impl EditorDefaults {
    pub(crate) fn capture(tree: &AppTree, fields: impl Iterator<Item = NodeId>) -> Self {
        let values = fields
            .filter_map(|id| {
                let node = tree.get(id)?;
                let NodeKind::TextField(field) = &node.kind else {
                    return None;
                };
                if field.kind == TextFieldKind::File
                    || node
                        .class
                        .raw()
                        .split_whitespace()
                        .any(|token| token == "readonly")
                {
                    return None;
                }
                Some((id, field.value.clone()))
            })
            .collect();
        Self(values)
    }

    pub(crate) fn ids(&self) -> impl Iterator<Item = NodeId> + '_ {
        self.0.iter().map(|(id, _)| *id)
    }

    pub(crate) fn restore(self, tree: &mut AppTree, panel: NodeId) {
        for (id, value) in self.0 {
            let still_owned = std::iter::successors(Some(id), |&node| tree.get(node)?.parent)
                .any(|node| node == panel);
            // While composing, a caret-only write must not become a held text.
            let caret_only = tree.is_composing(id)
                && matches!(tree.get(id).map(|node| &node.kind),
                    Some(NodeKind::TextField(field)) if field.value == value);
            if still_owned && !caret_only {
                tree.set_text_field_value(id, &value, value.len(), None);
            }
        }
    }
}

pub(crate) fn semantics(name: &str, description: Option<&str>) -> AccessSemantics {
    AccessSemantics {
        role: AccessRole::Group,
        name: Some(name.into()),
        description: description.map(str::to_owned),
        focusable: true,
        ..Default::default()
    }
}

/// Traverse ordinary panel content in document order. Nested floating
/// surfaces own their own focus and edit state.
pub(crate) fn descendants(
    tree: &AppTree,
    panel: NodeId,
    width: Option<f32>,
) -> impl Iterator<Item = NodeId> + '_ {
    let mut pending = tree
        .get(panel)
        .into_iter()
        .flat_map(|node| node.children.iter().rev().copied())
        .collect::<Vec<_>>();
    std::iter::from_fn(move || {
        while let Some(id) = pending.pop() {
            let Some(node) = tree.get(id) else { continue };
            if tree.presentation::<OutOfFlow>(id).is_some()
                || width.is_some_and(|width| node.resolved.at_viewport(width).hidden)
            {
                continue;
            }
            pending.extend(node.children.iter().rev().copied());
            return Some(id);
        }
        None
    })
}

/// Choose the first sequential focus stop below the closed panel. A nested
/// surface contributes its trigger, while its panel owns a separate order.
pub(crate) fn initial_focus(
    tree: &AppTree,
    panel: NodeId,
    width: f32,
    mut is_stop: impl FnMut(NodeId) -> bool,
) -> Option<NodeId> {
    use mikui_runtime::view_geometry::ElementAttributes;
    descendants(tree, panel, Some(width)).find(|&id| {
        let Some(node) = tree.get(id) else {
            return false;
        };
        if !is_stop(id) {
            return false;
        }
        let excluded = tree
            .presentation::<ElementAttributes>(id)
            .is_some_and(|attrs| {
                attrs.0.iter().any(|(name, value)| match *name {
                    "tabindex" => value.trim().parse::<i32>().is_ok_and(|index| index < 0),
                    "aria-disabled" | "aria-hidden" => value == "true",
                    _ => false,
                })
            });
        let semantics = mikui_runtime::tree_access_semantics(tree, node);
        !excluded && semantics.focusable && !semantics.disabled && !tree.inherits_disabled(id)
    })
}
