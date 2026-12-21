//! Bind headless decisions to the retained row identities and overlay stack.
use super::{
    overlay::{self, Bounds, Input},
    AnchorSpec, ElementAttributes, Kind, Level,
};
use crate::headless::menu::Outcome;
use mikui_runtime::{AppTree, NodeId};

pub(super) fn project(tree: &mut AppTree, root: NodeId, level: Level) {
    let Some((_, panel)) = overlay::parts(tree, root) else {
        return;
    };
    let Some(mut spec) = tree.binding::<AnchorSpec>(panel).cloned() else {
        return;
    };
    spec.focus = level
        .model
        .current
        .and_then(|i| level.rows.get(i))
        .map(|r| r.control);
    tree.set_binding(panel, spec);
    for (index, (row, item)) in level.rows.iter().zip(&level.model.items).enumerate() {
        let focused = level.model.current == Some(index);
        let slot = match &item.kind {
            Kind::Action => "dropdown-menu-item",
            Kind::Checkbox { .. } => "dropdown-menu-checkbox-item",
            Kind::Radio { .. } => "dropdown-menu-radio-item",
            Kind::Branch => "dropdown-menu-sub-trigger",
        };
        let mut attrs = vec![
            ("role", item.kind.role().into()),
            ("data-slot", slot.into()),
            ("aria-label", item.label.clone()),
            ("aria-disabled", item.disabled.to_string()),
            ("tabindex", if focused { "0" } else { "-1" }.into()),
        ];
        if matches!(item.kind, Kind::Branch) {
            attrs.push(("aria-haspopup", "menu".into()));
        }
        if row.danger {
            attrs.push(("data-variant", "destructive".into()));
        }
        if let (Some(mark), Some(checked)) = (row.mark, item.kind.checked()) {
            attrs.push(("aria-checked", checked.to_string()));
            crate::components::view::set_visible(tree, mark, checked);
        }
        tree.set_presentation(row.control, ElementAttributes(attrs));
        tree.set_presentation(row.control, level.recipe.surface(focused, row.danger));
    }
    tree.set_binding(root, level);
}

fn sync_check(tree: &mut AppTree, root: NodeId, key: &str, value: bool) {
    let Some(mut level) = tree.binding::<Level>(root).cloned() else {
        return;
    };
    level.model.sync_check(key, value);
    for child in level.rows.iter().filter_map(|row| row.child) {
        sync_check(tree, child, key, value);
    }
    project(tree, root, level);
}

fn open(tree: &mut AppTree, root: NodeId, last: bool, viewport: Bounds) -> Option<NodeId> {
    let (trigger, panel) = overlay::parts(tree, root)?;
    if !tree.get(panel)?.resolved.hidden {
        return tree.binding::<AnchorSpec>(panel)?.focus;
    }
    let mut level = tree.binding::<Level>(root)?.clone();
    level.model.edge(last);
    project(tree, root, level);
    overlay::open_control(tree, trigger, viewport)
}

pub(super) fn handle(
    tree: &mut AppTree,
    root: NodeId,
    target: NodeId,
    event: Input<'_>,
    viewport: Bounds,
) -> Option<NodeId> {
    let (trigger, panel) = overlay::parts(tree, root)?;
    let mut level = tree.binding::<Level>(root)?.clone();
    let layers = overlay::layers(tree, viewport);
    if target == trigger {
        match event {
            Input::Activate | Input::Key("ArrowUp" | "ArrowDown") => {}
            _ => return None,
        }
        if !tree.get(panel)?.resolved.hidden && event == Input::Activate {
            return overlay::dismiss(tree, true);
        }
        if let Some(top) = layers.last() {
            if overlay::anchored(tree, top.panel) && !overlay::contains(tree, top.panel, trigger) {
                overlay::dismiss(tree, true);
            }
        }
        return open(tree, root, event == Input::Key("ArrowUp"), viewport);
    }
    let depth = layers.iter().position(|l| l.root == root)?;
    let index = level.rows.iter().position(|r| r.control == target)?;
    let outcome = match event {
        Input::Hover => level.model.point(index)?,
        Input::Activate => level.model.select(index)?,
        Input::Key(key) => {
            if level.model.current != Some(index) {
                level.model.point(index)?;
            }
            level.model.key(key)?
        }
    };
    let current = level.model.current?;
    let row = level.rows[current].clone();
    let kind = level.model.items[current].kind.clone();
    if outcome == Outcome::Dismiss {
        return overlay::dismiss(tree, true);
    }
    if outcome == Outcome::Back {
        if root == level.top && !matches!(event, Input::Key("Escape")) {
            return None;
        }
        return overlay::dismiss(tree, false);
    }
    let same_branch = outcome == Outcome::Open
        && layers
            .get(depth + 1)
            .is_some_and(|l| Some(l.root) == row.child);
    if !same_branch {
        for _ in depth + 1..layers.len() {
            overlay::dismiss(tree, false)?;
        }
    }
    let top = level.top;
    project(tree, root, level);
    match outcome {
        Outcome::Focus => Some(row.control),
        Outcome::Open => open(tree, row.child?, false, viewport),
        Outcome::Select { close } => {
            if let Kind::Checkbox {
                key: Some(key),
                checked,
            } = &kind
            {
                sync_check(tree, top, key, *checked);
            }
            if let Some(value) = kind.checked() {
                if let Some(action) = row.change[usize::from(value)] {
                    tree.fire_action(action);
                }
            }
            if let Some(action) = row.action {
                tree.fire_action(action);
            }
            if close {
                overlay::dismiss(tree, true)
            } else {
                Some(row.control)
            }
        }
        Outcome::Back | Outcome::Dismiss => None,
    }
}
