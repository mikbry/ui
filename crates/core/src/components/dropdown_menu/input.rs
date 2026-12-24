//! Bind headless decisions to the retained row identities and overlay stack.
use super::{
    overlay::{self, Bounds, Input},
    AnchorSpec, ElementAttributes, Kind, Level,
};
use crate::headless::menu::Outcome;
use mikui_runtime::{ActionId, AppTree, NodeId};

pub(super) fn project(tree: &mut AppTree, root: NodeId, level: Level) {
    let Some((trigger, panel)) = overlay::parts(tree, root) else {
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
            Kind::Action => level.slots.name("dropdown-menu-item", "menubar-item"),
            Kind::Checkbox { .. } => level
                .slots
                .name("dropdown-menu-checkbox-item", "menubar-checkbox-item"),
            Kind::Radio { .. } => level
                .slots
                .name("dropdown-menu-radio-item", "menubar-radio-item"),
            Kind::Branch => level
                .slots
                .name("dropdown-menu-sub-trigger", "menubar-sub-trigger"),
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
        if row.inset {
            attrs.push(("data-inset", "true".into()));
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
    if tree.presentation::<super::ChoiceLabel>(trigger).is_some() {
        if let Some(selected) = level
            .model
            .items
            .iter()
            .find(|item| matches!(item.kind, Kind::Radio { checked: true, .. }))
        {
            if let Some(mikui_runtime::NodeKind::Button(b)) =
                tree.get(trigger).map(|node| &node.kind)
            {
                tree.set_button_state(trigger, &selected.label, b.disabled);
            }
        }
    }
    tree.set_binding(root, level);
}

fn sync_check(tree: &mut AppTree, root: NodeId, key: &str, value: bool) {
    let Some(mut level) = tree.binding::<Level>(root).cloned() else {
        return;
    };
    level
        .model
        .sync_check_with_policy(key, value, &level.fixed_checks);
    for child in level.rows.iter().filter_map(|row| row.child) {
        sync_check(tree, child, key, value);
    }
    project(tree, root, level);
}

/// Chosen starting focus depends on how the user opened the menu.
#[derive(Clone, Copy)]
pub(in crate::components) enum InitialFocus {
    First,
    Last,
    Panel,
}

pub(in crate::components) fn open(
    tree: &mut AppTree,
    root: NodeId,
    initial: InitialFocus,
    viewport: Bounds,
) -> Option<NodeId> {
    let (trigger, panel) = overlay::parts(tree, root)?;
    if !tree.get(panel)?.resolved.hidden {
        return Some(tree.binding::<AnchorSpec>(panel)?.focus.unwrap_or(panel));
    }
    let mut level = tree.binding::<Level>(root)?.clone();
    match initial {
        InitialFocus::First => level.model.edge(false),
        InitialFocus::Last => level.model.edge(true),
        InitialFocus::Panel => level.model.current = None,
    }
    project(tree, root, level);
    overlay::open_control(tree, trigger, viewport)
}

pub(super) fn handle(
    tree: &mut AppTree,
    root: NodeId,
    target: NodeId,
    event: Input<'_>,
    viewport: Bounds,
    actions: &mut Vec<ActionId>,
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
        let initial = if event == Input::Key("ArrowUp") {
            InitialFocus::Last
        } else {
            InitialFocus::First
        };
        return open(tree, root, initial, viewport);
    }
    let depth = layers.iter().position(|l| l.root == root)?;
    let index = level.rows.iter().position(|r| r.control == target);
    if level.slots == super::Slots::Menubar {
        if let Input::Key(key @ ("ArrowLeft" | "ArrowRight")) = event {
            let backwards = (key == "ArrowLeft") != level.model.rtl;
            let opens_submenu = index.is_some_and(|i| level.rows[i].child.is_some());
            // Back leaves a nested popup on its parent action. Only a
            // top-level Back moves to the previous trigger.
            if backwards && root != level.top {
                return overlay::dismiss(tree, false);
            }
            if backwards || !opens_submenu {
                if let Some(focus) =
                    crate::components::menubar::switch_from_panel(tree, level.top, key, viewport)
                {
                    return Some(focus);
                }
            }
        }
        if target == panel && index.is_none() {
            return match event {
                Input::Key("Escape") => overlay::dismiss(tree, false),
                Input::Key("Tab") => overlay::dismiss(tree, true),
                Input::Key(key) => {
                    let item = level.model.focus_from_panel(key)?;
                    let control = level.rows[item].control;
                    project(tree, root, level);
                    Some(control)
                }
                _ => None,
            };
        }
    }
    let index = index?;
    let (outcome, checked_change) = match event {
        Input::Hover => (level.model.point(index)?, None),
        Input::Activate | Input::Key("Enter" | " ") => {
            level.model.select_with_checks(index, &level.fixed_checks)?
        }
        Input::Key(key) => {
            if level.model.current != Some(index) {
                level.model.point(index)?;
            }
            (level.model.key(key)?, None)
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
    let initial = if level.slots == super::Slots::Menubar
        && matches!(event, Input::Activate | Input::Hover)
    {
        InitialFocus::Panel
    } else {
        InitialFocus::First
    };
    project(tree, root, level);
    match outcome {
        Outcome::Focus => Some(row.control),
        Outcome::Open => open(tree, row.child?, initial, viewport),
        Outcome::Select { close } => {
            // A decided entry asks for the other value and changes nothing.
            let wanted = kind.checked().map(|checked| match kind {
                Kind::Radio { .. } => true,
                _ => !checked,
            });
            if let Some(value) =
                wanted.filter(|&value| row.decided && kind.checked() != Some(value))
            {
                tree.request_run();
                actions.extend(row.change[usize::from(value)]);
            }
            if let Some(value) = checked_change {
                if let Kind::Checkbox { key: Some(key), .. } = &kind {
                    sync_check(tree, top, key, value);
                }
                actions.extend(row.change[usize::from(value)]);
            }
            actions.extend(row.action);
            if close {
                overlay::dismiss(tree, true)
            } else {
                Some(row.control)
            }
        }
        Outcome::Back | Outcome::Dismiss => None,
    }
}
