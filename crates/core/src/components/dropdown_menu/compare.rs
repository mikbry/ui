//! What a menu keeps when its view runs again.
//!
//! `Level` holds both what the view declared (entries, labels, ids) and the
//! menu's own state (the current row and the checked values). The engine keeps
//! the live one, and this hook then merges the two and projects the result with
//! the menu's own code.

use mikui_runtime::reconcile::{Facts, Ids, RemapIds};
use mikui_runtime::view_geometry::ElementAttributes;
use mikui_runtime::{AppTree, NodeId, NodeKind};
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

/// A trigger that reflects the choice shows the chosen entry, so its label is
/// the menu's own. The hook writes the given one while nothing is chosen.
const REFLECTED: Facts = Facts {
    own_text: true,
    ..Facts::NONE
};

/// Declare what a comparison must keep of a freshly lowered menu. `given` is a
/// trigger that reflects the choice and the label the view gave it.
pub(super) fn keep_state(tree: &mut AppTree, top: NodeId, given: Option<(NodeId, String)>) {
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
    if let Some((trigger, _)) = &given {
        tree.set_facts(*trigger, &REFLECTED);
    }
    tree.set_after_run(top, move |live, _, ids| {
        merge(live, &view, given.as_ref(), ids)
    });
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

fn merge(
    live: &mut AppTree,
    view: &[(NodeId, NodeId, Level, AnchorSpec)],
    given: Option<&(NodeId, String)>,
    ids: &Ids,
) {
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
    // While nothing is chosen, the trigger shows what the view gave.
    let chosen = merged.first().is_some_and(|(_, _, level, _)| {
        let items = level.model.items.iter();
        items
            .map(|item| &item.kind)
            .any(|kind| matches!(kind, Kind::Radio { checked: true, .. }))
    });
    if let Some((trigger, label)) = given.filter(|_| !chosen) {
        let trigger = ids.node(*trigger);
        if let Some(NodeKind::Button(button)) = live.get(trigger).map(|node| &node.kind) {
            let disabled = button.disabled;
            live.set_button_state(trigger, label, disabled);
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
    use crate::components::{overlay, Button, DropdownMenu, MenuEntry, Mikui};
    use mikui_runtime::reconcile::{reconcile, Outcome};
    use mikui_runtime::tree::Retired;
    use mikui_runtime::{AppTree, NodeId, NodeKind};

    /// The trigger's label shows the chosen radio entry. `chosen` is the
    /// view's start value for the second one.
    fn menu(trigger: &str, large: &str, chosen: bool) -> DropdownMenu {
        DropdownMenu::new(Button::new(trigger))
            .reflect_choice()
            .entries([
                MenuEntry::new("Small").radio("size", false),
                MenuEntry::new(large).radio("size", chosen),
            ])
    }

    fn run(live: &mut AppTree, view: DropdownMenu) -> Outcome {
        let spare = Mikui::new().child(view).into_parts().0;
        let (root, spare_root) = (live.root(), spare.root());
        reconcile(live, root, spare, spare_root, &mut Retired::default()).unwrap()
    }

    /// The menu's root and its trigger.
    fn parts(live: &AppTree) -> (NodeId, NodeId) {
        let root = live.get(live.root()).unwrap().children[0];
        (root, live.get(root).unwrap().children[0])
    }

    fn label(live: &AppTree) -> &str {
        match &live.get(parts(live).1).unwrap().kind {
            NodeKind::Button(button) => &button.label,
            _ => unreachable!(),
        }
    }

    fn choose_large(live: &mut AppTree) {
        let (root, trigger) = parts(live);
        let large = live.binding::<super::Level>(root).unwrap().rows[1].control;
        let viewport = overlay::Bounds {
            x: 0.,
            y: 0.,
            width: 800.,
            height: 600.,
        };
        for target in [trigger, large] {
            overlay::route(live, target, overlay::Input::Activate, viewport);
        }
    }

    #[test]
    fn a_reflected_choice_is_left_untouched_by_an_equal_run() {
        let mut live = AppTree::new();
        run(&mut live, menu("Size", "Large", false));
        choose_large(&mut live);
        assert_eq!(label(&live), "Large");
        assert!(!run(&mut live, menu("Size", "Large", false)).changed);
        assert_eq!(label(&live), "Large");
    }

    #[test]
    fn a_reflected_label_follows_the_given_one_while_nothing_is_chosen() {
        let mut live = AppTree::new();
        run(&mut live, menu("Size", "Large", false));
        assert!(run(&mut live, menu("Width", "Large", false)).changed);
        assert_eq!(label(&live), "Width");
        assert!(!run(&mut live, menu("Width", "Large", false)).changed);
    }

    #[test]
    fn a_reflected_label_follows_the_chosen_entrys_new_label() {
        let mut live = AppTree::new();
        run(&mut live, menu("Size", "Large", false));
        choose_large(&mut live);
        run(&mut live, menu("Size", "Larger", false));
        assert_eq!(label(&live), "Larger");
    }

    #[test]
    fn a_start_value_that_is_not_taken_does_not_label_the_trigger() {
        use crate::application::{Application, Window};
        use crate::platform::{PlatformEvent, TestPlatform, TimerToken};
        use std::time::Duration;

        let app = Application::new();
        let chosen = app.state(false);
        let app = app.window(Window::new().view(move |_| menu("Size", "Large", chosen.get())));
        let steps = std::rc::Rc::new(std::cell::Cell::new(0));
        let taken = std::rc::Rc::clone(&steps);
        app.run_on(&mut TestPlatform::new(), move |mut cx| {
            match cx.event {
                PlatformEvent::Started => {}
                PlatformEvent::Timer(_) => {
                    let id = cx.shared.window_ids()[0];
                    let window = cx.windows.get_mut(id).expect("open");
                    // The entry stays unchecked, so the given label stays.
                    assert_eq!(label(&window.tree), "Size");
                    chosen.set(true);
                    taken.set(taken.get() + 1);
                }
                _ => return,
            }
            if taken.get() < 2 {
                cx.platform.set_timer(Duration::ZERO, TimerToken::new(1));
            }
        })
        .expect("run");
        assert_eq!(steps.get(), 2);
    }
}
