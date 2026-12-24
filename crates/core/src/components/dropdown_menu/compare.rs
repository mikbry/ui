//! Trial of the comparison: what a menu keeps when its view runs again.
//!
//! `Level` holds both what the view declared (entries, labels, ids) and the
//! menu's own state (the current row and the checked values). The engine keeps
//! the live one, and this hook then merges the two and projects the result with
//! the menu's own code.

use mikui_runtime::reconcile::{Ids, RemapIds};
use mikui_runtime::view_geometry::ElementAttributes;
use mikui_runtime::{AppTree, NodeId};
use mikui_style::element::Surface;

use super::{input, overlay, AnchorSpec, Kind, Level, Row, SHOWN};

impl RemapIds for Level {
    fn remap_ids(&self, ids: &Ids) -> Self {
        let action = |action: Option<_>| action.map(|id| ids.action(id));
        Self {
            rows: self
                .rows
                .iter()
                .map(|row| Row {
                    control: ids.node(row.control),
                    mark: row.mark.map(|id| ids.node(id)),
                    child: row.child.map(|id| ids.node(id)),
                    action: action(row.action),
                    change: row.change.map(action),
                    ..*row
                })
                .collect(),
            top: ids.node(self.top),
            ..self.clone()
        }
    }
}

/// The levels of the menu at `top` with their panel's anchor, parents first.
fn levels(tree: &AppTree, top: NodeId) -> Vec<(NodeId, NodeId, Level, AnchorSpec)> {
    let mut found = Vec::new();
    let mut pending = vec![top];
    while let Some(root) = pending.pop() {
        let Some((_, panel)) = overlay::parts(tree, root) else {
            continue;
        };
        if let (Some(level), Some(spec)) = (
            tree.binding::<Level>(root),
            tree.binding::<AnchorSpec>(panel),
        ) {
            pending.extend(level.rows.iter().filter_map(|row| row.child));
            found.push((root, panel, level.clone(), spec.clone()));
        }
    }
    found
}

/// Declare what a comparison must keep of a freshly lowered menu.
pub(super) fn keep_state(tree: &mut AppTree, top: NodeId) {
    let view = levels(tree, top);
    for (root, panel, level, _) in &view {
        tree.declare_ids::<Level>(*root);
        tree.declare_own::<Level>(*root);
        tree.declare_own::<AnchorSpec>(*panel);
        tree.set_facts(*panel, &SHOWN);
        for row in &level.rows {
            tree.declare_own::<ElementAttributes>(row.control);
            tree.declare_own::<Surface>(row.control);
            if let Some(mark) = row.mark {
                tree.set_facts(mark, &SHOWN);
            }
        }
    }
    tree.set_after_run(top, move |live, _, ids| merge(live, &view, ids));
}

fn group(kind: &Kind) -> Option<&str> {
    match kind {
        Kind::Radio { group, .. } => Some(group),
        _ => None,
    }
}

fn set_checked(kind: &mut Kind, value: bool) {
    if let Kind::Checkbox { checked, .. } | Kind::Radio { checked, .. } = kind {
        *checked = value;
    }
}

/// Take the checked values and the current row of `old` into `new`. Rows are
/// the same when the comparison matched their controls. Returns the check keys
/// whose value was carried.
fn carry(new: &mut Level, old: &Level) -> Vec<(String, bool)> {
    let at = |control| old.rows.iter().position(|row| row.control == control);
    let mut keys = Vec::new();
    let mut carried = Vec::new();
    for (index, row) in new.rows.iter().enumerate() {
        let before = at(row.control).map(|old_at| &old.model.items[old_at].kind);
        let kind = &mut new.model.items[index].kind;
        let same = |before: &&Kind| {
            std::mem::discriminant(*before) == std::mem::discriminant(kind)
                && group(before) == group(kind)
        };
        let value = before.filter(same).and_then(Kind::checked);
        let value = value.filter(|_| !new.fixed_checks[index]);
        carried.push(value.is_some());
        if let Some(value) = value {
            set_checked(kind, value);
            if let Kind::Checkbox { key: Some(key), .. } = kind {
                keys.push((key.clone(), value));
            }
        }
    }
    // A radio group keeps one value: a given one, else a carried one.
    let chosen = |level: &Level, name: &str, wanted: &[bool]| {
        level.model.items.iter().zip(wanted).any(|(item, &wanted)| {
            wanted && group(&item.kind) == Some(name) && item.kind.checked() == Some(true)
        })
    };
    for index in 0..new.rows.len() {
        let Some(name) = group(&new.model.items[index].kind).map(str::to_owned) else {
            continue;
        };
        let fixed = new.fixed_checks[index];
        let lost = !fixed && chosen(new, &name, &new.fixed_checks)
            || !fixed && !carried[index] && chosen(new, &name, &carried);
        if lost {
            set_checked(&mut new.model.items[index].kind, false);
        }
    }
    // A current row that is gone or disabled leaves the view's first enabled
    // row current: without one, an open menu would get no more keys.
    new.model.current = old.model.current.and_then(|old_at| {
        let control = old.rows.get(old_at)?.control;
        let same = new.rows.iter().position(|row| row.control == control);
        same.filter(|&index| !new.model.items[index].disabled)
            .or(new.model.current)
    });
    keys
}

fn merge(live: &mut AppTree, view: &[(NodeId, NodeId, Level, AnchorSpec)], ids: &Ids) {
    let mut keys = Vec::new();
    let mut merged: Vec<_> = view
        .iter()
        .map(|(root, panel, level, spec)| {
            let root = ids.node(*root);
            let mut level = level.remap_ids(ids);
            // An inserted level has nothing to keep.
            let old = live.binding::<Level>(root);
            if let Some(old) = old.filter(|_| !ids.is_inserted(root)) {
                keys.extend(carry(&mut level, old));
            }
            (root, ids.node(*panel), level, spec.remap_ids(ids))
        })
        .collect();
    for (_, _, level, _) in &mut merged {
        for (name, value) in &keys {
            level
                .model
                .sync_check_with_policy(name, *value, &level.fixed_checks);
        }
    }
    for (root, panel, level, mut spec) in merged {
        // `project` sets the focus too. Writing it once keeps a run that
        // changes nothing from counting as a change.
        let current = level.model.current;
        spec.focus = current.and_then(|i| level.rows.get(i)).map(|r| r.control);
        live.set_binding(panel, spec);
        input::project(live, root, level);
    }
}

#[cfg(test)]
mod tests {
    use crate::components::trial::Trial;
    use crate::components::{overlay, Button, DropdownMenu, MenuEntry};
    use mikui_runtime::NodeId;

    /// The trigger's label shows the chosen radio entry, but it is also the
    /// view's input. A run writes the given label and the hook writes the
    /// chosen one back: right on screen, but counted as a change.
    #[test]
    fn way_a_cannot_leave_a_reflected_choice_untouched() {
        let menu = || {
            DropdownMenu::new(Button::new("Size"))
                .reflect_choice()
                .entries([
                    MenuEntry::new("Small").radio("size", true),
                    MenuEntry::new("Large").radio("size", false),
                ])
        };
        let trial = Trial::new(menu());
        let viewport = overlay::Bounds {
            x: 0.,
            y: 0.,
            width: 800.,
            height: 600.,
        };
        let (trigger, large): (NodeId, NodeId) = {
            let tree = trial.live.borrow();
            let root = tree.get(tree.root()).unwrap().children[0];
            let level = tree.binding::<super::Level>(root).unwrap();
            let trigger = tree.get(root).unwrap().children[0];
            (trigger, level.rows[1].control)
        };
        for target in [trigger, large] {
            let mut tree = trial.live.borrow_mut();
            overlay::route(&mut tree, target, overlay::Input::Activate, viewport);
        }
        let label = || {
            let tree = trial.live.borrow();
            match &tree.get(trigger).unwrap().kind {
                mikui_runtime::NodeKind::Button(button) => button.label.clone(),
                _ => unreachable!(),
            }
        };
        assert_eq!(label(), "Large");
        let before = trial.live.borrow().subtree_revision(trial.root());
        trial.run(menu()).unwrap();
        assert_eq!(label(), "Large");
        let after = trial.live.borrow().subtree_revision(trial.root());
        assert_ne!(after, before, "wrong: nothing differs");
    }
}
