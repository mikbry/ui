//! Timed activation of a floating surface, independent of host clocks.

use super::{AnchorSpec, Bounds, Control};
use crate::headless::preview::Timing;
use mikui_runtime::{AppTree, NodeId, NodeKind};
use std::time::Duration;

pub(crate) fn bind_hover_anchor(tree: &mut AppTree, trigger: NodeId, timing: Timing) {
    tree.set_binding(trigger, timing);
    // A pin or a running delay is the overlay's state; the rest is the view's.
    tree.declare_own::<Timing>(trigger);
    tree.set_after_run(trigger, move |live, trigger, _| {
        if let Some(mut kept) = live.binding::<Timing>(trigger).copied() {
            kept.configure(timing);
            live.set_binding(trigger, kept);
        }
    });
}

pub(crate) fn hover_anchor_pinned(tree: &AppTree, trigger: NodeId) -> bool {
    super::expanded(tree, trigger) && tree.binding::<Timing>(trigger).is_some_and(Timing::pinned)
}

pub(crate) fn pin_hover_anchor(tree: &mut AppTree, trigger: NodeId) {
    if let Some(mut timing) = tree.binding::<Timing>(trigger).copied() {
        timing.pin();
        tree.set_binding(trigger, timing);
    }
}

pub(super) fn activate(tree: &mut AppTree, trigger: NodeId, viewport: Bounds) -> Option<NodeId> {
    let mut timing = *tree.binding::<Timing>(trigger)?;
    if timing.dismiss_on_press {
        dismiss_hover_anchor(tree, trigger);
    }
    if !timing.open_on_press {
        return None;
    }
    if super::expanded(tree, trigger) {
        return dismiss_hover_anchor(tree, trigger).then_some(trigger);
    }
    let focus = super::open_control(tree, trigger, viewport)?;
    timing.pin();
    tree.set_binding(trigger, timing);
    // A press enters the first enabled control. Passive hover never moves focus.
    let (_, panel) = parts(tree, trigger)?;
    Some(
        super::owned(tree, panel, viewport.width)
            .into_iter()
            .find(|&id| match tree.get(id).map(|node| &node.kind) {
                Some(NodeKind::Button(button)) => {
                    button.on_press.is_some()
                        || button
                            .details
                            .as_ref()
                            .is_some_and(|details| details.href.is_some())
                        || hover_anchor(tree, id)
                }
                Some(_) => true,
                None => false,
            })
            .unwrap_or(focus),
    )
}

/// A trigger whose overlay opens after continuous hover or focus.
pub fn hover_anchor(tree: &AppTree, trigger: NodeId) -> bool {
    parts(tree, trigger).is_some()
}

/// Whether a press on this trigger opens and closes its preview.
pub fn opens_on_press(tree: &AppTree, trigger: NodeId) -> bool {
    tree.binding::<Timing>(trigger)
        .is_some_and(|timing| timing.open_on_press)
}

/// Whether keyboard focus alone can start a preview.
pub fn preview_on_focus(tree: &AppTree, trigger: NodeId) -> bool {
    tree.binding::<Timing>(trigger)
        .is_some_and(|timing| !timing.pointer_only)
}

/// Whether keyboard navigation takes precedence over pointer dwell.
pub fn immediate_focus(tree: &AppTree, trigger: NodeId) -> bool {
    tree.binding::<Timing>(trigger)
        .is_some_and(|timing| timing.immediate_focus)
}

/// Whether pressing a control should cancel its pending or visible preview.
pub fn dismiss_on_press(tree: &AppTree, trigger: NodeId) -> bool {
    tree.binding::<Timing>(trigger)
        .is_some_and(|timing| timing.dismiss_on_press)
}

/// All currently mounted timed anchor triggers, including closed ones.
pub fn hover_triggers(tree: &AppTree) -> Vec<NodeId> {
    tree.nodes()
        .filter_map(|node| hover_anchor(tree, node.id).then_some(node.id))
        .collect()
}

/// Resolve the timed trigger for a hit on the trigger or its open surface.
pub fn hover_trigger_for(tree: &AppTree, node: NodeId) -> Option<NodeId> {
    for id in std::iter::successors(Some(node), |id| tree.get(*id)?.parent) {
        if hover_anchor(tree, id) {
            return Some(id);
        }
        let current = tree.get(id)?;
        if let Some((trigger, panel)) = current.parent.and_then(|parent| super::parts(tree, parent))
        {
            if panel == id && !current.resolved.hidden && hover_anchor(tree, trigger) {
                return Some(trigger);
            }
        }
    }
    None
}

fn parts(tree: &AppTree, trigger: NodeId) -> Option<(NodeId, NodeId)> {
    tree.binding::<Timing>(trigger)?;
    let Control::Open(root) = *tree.binding::<Control>(trigger)? else {
        return None;
    };
    let (mounted, panel) = super::parts(tree, root)?;
    (mounted == trigger).then_some((root, panel))
}

pub(super) fn suppress(tree: &mut AppTree, trigger: NodeId) {
    if let Some(mut timing) = tree.binding::<Timing>(trigger).copied() {
        timing.suppress();
        tree.set_binding(trigger, timing);
    }
}

fn close(tree: &mut AppTree, root: NodeId, panel: NodeId) -> bool {
    let mut stack = super::stack(tree);
    if stack.get(root).is_none() {
        return false;
    }
    let branch = stack
        .entries()
        .filter_map(|entry| {
            let (control, child) = super::parts(tree, entry.node)?;
            (entry.node == root || super::contains(tree, panel, control))
                .then_some((entry.node, child))
        })
        .collect::<Vec<_>>();
    for (id, child) in branch.into_iter().rev() {
        stack.remove(id);
        super::set_panel_visible(tree, child, false);
    }
    tree.set_binding(tree.root(), stack);
    true
}

/// Dismiss a timed surface and suppress reopening until the active area is left.
pub fn dismiss_hover_anchor(tree: &mut AppTree, trigger: NodeId) -> bool {
    let Some((root, panel)) = parts(tree, trigger) else {
        return false;
    };
    suppress(tree, trigger);
    close(tree, root, panel)
}

pub(super) fn dismiss_unrelated(tree: &mut AppTree, target: NodeId) {
    let stack = super::stack(tree);
    let triggers = stack
        .entries()
        .filter_map(|entry| {
            let (trigger, panel) = super::parts(tree, entry.node)?;
            (hover_anchor(tree, trigger) && !super::contains(tree, panel, target))
                .then_some(trigger)
        })
        .collect::<Vec<_>>();
    for trigger in triggers.into_iter().rev() {
        dismiss_hover_anchor(tree, trigger);
    }
}

/// Advance the dwell state for an anchor. `active` combines pointer and keyboard focus
/// across its trigger and open panel. `now` is monotonic with any consistent epoch.
/// Returns a visibility change and time to the next transition, if one is pending.
pub fn update_hover_anchor(
    tree: &mut AppTree,
    trigger: NodeId,
    active: bool,
    now: Duration,
    viewport: Bounds,
) -> (bool, Option<Duration>) {
    update_preview(tree, trigger, active, false, now, viewport)
}

/// Advance a timed preview with the keyboard-focus signal kept separate
/// from pointer dwell. An unavailable trigger always counts as inactive.
pub fn update_preview(
    tree: &mut AppTree,
    trigger: NodeId,
    active: bool,
    focused: bool,
    now: Duration,
    viewport: Bounds,
) -> (bool, Option<Duration>) {
    let Some((root, panel)) = parts(tree, trigger) else {
        return (false, None);
    };
    let mut changed = super::reconcile(tree, viewport);
    let Some(mut timing) = tree.binding::<Timing>(trigger).copied() else {
        return (changed, None);
    };
    let stack = super::stack(tree);
    let open = stack.get(root).is_some();
    let available = !tree.is_hidden_at_viewport(trigger, viewport.width)
        && !tree.inherits_disabled(trigger)
        && (matches!(tree.get(trigger).map(|node| &node.kind), Some(NodeKind::Button(props)) if !props.disabled)
            || super::routed(tree, trigger))
        && stack
            .entries()
            .rev()
            .filter_map(|entry| super::parts(tree, entry.node))
            .find(|&(control, _)| !hover_anchor(tree, control))
            .is_none_or(|(_, top)| {
                super::contains(tree, top, trigger) || super::contains(tree, panel, top)
            });
    let (next, wake) = timing.update(open, active && available, focused, now);
    tree.set_binding(trigger, timing);
    if !available || (open && !next) {
        return (
            close(tree, root, panel) || changed,
            available.then_some(wake).flatten(),
        );
    }
    if open || !next {
        return (changed, wake);
    }

    changed |= super::open_control(tree, trigger, viewport).is_some();
    (changed, wake)
}

/// True for the floating content owned by a timed anchor.
pub fn hover_panel(tree: &AppTree, panel: NodeId) -> bool {
    tree.binding::<AnchorSpec>(panel).is_some()
        && tree
            .get(panel)
            .and_then(|node| node.parent)
            .and_then(|root| super::parts(tree, root))
            .is_some_and(|(trigger, content)| content == panel && hover_anchor(tree, trigger))
}
