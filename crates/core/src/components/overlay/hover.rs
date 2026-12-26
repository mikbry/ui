//! Timed activation of a floating surface, independent of host clocks.

use super::{AnchorSpec, Bounds, Control};
use crate::headless::preview::{preview_target, Timing};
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

pub(super) fn dismiss_unrelated(tree: &mut AppTree, target: NodeId, passive: bool) {
    let stack = super::stack(tree);
    let held = stack
        .entries()
        .filter_map(|entry| super::parts(tree, entry.node))
        .filter(|&(trigger, _)| passive && hover_anchor_pinned(tree, trigger))
        .map(|(trigger, _)| trigger)
        .collect::<Vec<_>>();
    let triggers = stack
        .entries()
        .filter_map(|entry| {
            let (trigger, panel) = super::parts(tree, entry.node)?;
            // Closing a panel closes what is in it, so a panel around a held
            // surface stays too. A group still shows one of its triggers.
            let spared = held.iter().any(|&held| {
                (held == trigger || super::contains(tree, panel, held))
                    && !super::peer_triggers(tree, held, target)
            });
            (hover_anchor(tree, trigger) && !spared && !super::contains(tree, panel, target))
                .then_some(trigger)
        })
        .collect::<Vec<_>>();
    for trigger in triggers.into_iter().rev() {
        dismiss_hover_anchor(tree, trigger);
    }
}

/// Whether a surface that a press holds open was opened from inside this panel.
/// Closing the panel would close that surface too, so a timeout leaves it.
fn holds_pinned(tree: &AppTree, panel: NodeId) -> bool {
    super::stack(tree)
        .entries()
        .filter_map(|entry| super::parts(tree, entry.node))
        .any(|(held, _)| hover_anchor_pinned(tree, held) && super::contains(tree, panel, held))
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
    if !available || (open && !next && !holds_pinned(tree, panel)) {
        return (
            close(tree, root, panel) || changed,
            available.then_some(wake).flatten(),
        );
    }
    if open || !next {
        return (changed, wake);
    }

    changed |= super::transition(tree, trigger, viewport, true).is_some();
    (changed, wake)
}

/// Whether this trigger's surface is one that hover or focus shows, not one a
/// press holds open. Such a preview takes neither the focus nor a press.
pub fn passive_preview(tree: &AppTree, trigger: NodeId) -> bool {
    hover_anchor(tree, trigger) && !hover_anchor_pinned(tree, trigger)
}

/// Whether `target`, the timed trigger now pointed at or focused, keeps
/// `trigger` active: it is that trigger or lies in its open surface.
pub fn preview_active(tree: &AppTree, trigger: NodeId, target: Option<NodeId>) -> bool {
    target.is_some_and(|id| {
        trigger == id
            || super::stack(tree).entries().any(|entry| {
                super::parts(tree, entry.node).is_some_and(|(control, panel)| {
                    control == trigger && super::contains(tree, panel, id)
                })
            })
    })
}

/// What a host knows when it runs [`Previews::drive`].
#[derive(Clone, Copy, Debug)]
pub struct PreviewInput {
    /// The timed trigger under the pointer, as [`hover_trigger_for`] resolves it.
    pub pointer: Option<NodeId>,
    /// The focused node.
    pub focus: Option<NodeId>,
    /// The node that shows the focus ring.
    pub ring: Option<NodeId>,
    /// Monotonic, with any consistent epoch.
    pub now: Duration,
    pub viewport: Bounds,
}

/// What a host keeps between two runs over its timed previews. Start anew
/// when the tree is replaced.
#[derive(Clone, Copy, Debug, Default)]
pub struct Previews {
    target: Option<NodeId>,
    pointer: Option<NodeId>,
    focus: Option<NodeId>,
}

impl Previews {
    /// Advance every timed preview. `allowed` says whether the host lets a
    /// trigger be active: it is visible, and nothing of the host's covers it.
    /// Returns whether a surface opened or closed, and the time to the next
    /// transition, if one is pending.
    pub fn drive(
        &mut self,
        tree: &mut AppTree,
        input: PreviewInput,
        allowed: impl Fn(&AppTree, NodeId) -> bool,
    ) -> (bool, Option<Duration>) {
        // A trigger focused by a pointer previews on hover only.
        let focused = input
            .focus
            .filter(|&id| input.ring == Some(id) || !hover_anchor(tree, id))
            .and_then(|id| hover_trigger_for(tree, id));
        let keyboard = focused.filter(|&id| immediate_focus(tree, id));
        let target = preview_target(
            keyboard,
            input.pointer,
            self.focus,
            self.pointer,
            self.target,
        )
        // A pointer-only trigger must not open on Tab. A link inside an
        // already open panel still retains that panel while keyboard-focused.
        .or(focused
            .filter(|&trigger| input.focus != Some(trigger) || preview_on_focus(tree, trigger)));
        // Deliver leave before enter. A pending close still needs wakeups
        // while its layer remains visible. No full tree scan on redraw.
        let stack = super::stack(tree);
        let open = stack
            .entries()
            .filter_map(|entry| super::parts(tree, entry.node))
            .map(|(trigger, _)| trigger);
        let mut triggers = Vec::new();
        for trigger in self.target.into_iter().chain(open).chain(target) {
            if hover_anchor(tree, trigger) && !triggers.contains(&trigger) {
                triggers.push(trigger);
            }
        }
        *self = Self {
            target,
            pointer: input.pointer,
            focus: keyboard,
        };
        let mut changed = false;
        let mut next = None;
        for trigger in triggers {
            let active = preview_active(tree, trigger, target) && allowed(tree, trigger);
            let (moved, delay) = update_preview(
                tree,
                trigger,
                active,
                keyboard == Some(trigger),
                input.now,
                input.viewport,
            );
            changed |= moved;
            next = next.into_iter().chain(delay).min();
        }
        (changed, next)
    }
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::components::{Button, HoverCard, Mikui, Tooltip};

    const VIEWPORT: Bounds = Bounds {
        x: 0.,
        y: 0.,
        width: 800.,
        height: 600.,
    };

    fn ms(ms: u64) -> Duration {
        Duration::from_millis(ms)
    }

    fn input(pointer: Option<NodeId>, focus: Option<NodeId>, at: u64) -> PreviewInput {
        PreviewInput {
            pointer,
            focus,
            ring: focus,
            now: ms(at),
            viewport: VIEWPORT,
        }
    }

    fn open(tree: &AppTree, triggers: [NodeId; 2]) -> [bool; 2] {
        triggers.map(|trigger| super::super::expanded(tree, trigger))
    }

    fn run(
        previews: &mut Previews,
        tree: &mut AppTree,
        given: PreviewInput,
    ) -> (bool, Option<Duration>) {
        previews.drive(tree, given, |_, _| true)
    }

    fn two_triggers(app: &Mikui) -> [NodeId; 2] {
        let triggers = hover_triggers(app.tree());
        [triggers[0], triggers[1]]
    }

    #[test]
    fn the_left_preview_closes_before_the_entered_one_opens() {
        let card = |label: &str| HoverCard::with_trigger(Button::new(label)).content("Body");
        let mut app = Mikui::new().child(card("A")).child(card("B"));
        let ids @ [a, b] = two_triggers(&app);
        let tree = app.tree_mut();
        let mut previews = Previews::default();

        assert_eq!(
            run(&mut previews, tree, input(Some(a), None, 0)),
            (false, Some(ms(700)))
        );
        assert!(run(&mut previews, tree, input(Some(a), None, 700)).0);
        assert_eq!(open(tree, ids), [true, false]);
        // The close of the one left is the nearer of the two deadlines.
        assert_eq!(
            run(&mut previews, tree, input(Some(b), None, 1_000)),
            (false, Some(ms(300)))
        );
        assert_eq!(
            run(&mut previews, tree, input(Some(b), None, 1_300)),
            (true, Some(ms(400)))
        );
        assert_eq!(open(tree, ids), [false, false]);
        assert_eq!(
            run(&mut previews, tree, input(Some(b), None, 1_700)),
            (true, None)
        );
        assert_eq!(open(tree, ids), [false, true]);
    }

    #[test]
    fn the_newer_of_the_pointer_and_the_focus_wins() {
        let tip = |label: &str| Tooltip::description(Button::new(label), "Tip");
        let mut app = Mikui::new().child(tip("A")).child(tip("B"));
        let ids @ [a, b] = two_triggers(&app);
        let tree = app.tree_mut();
        let mut previews = Previews::default();

        run(&mut previews, tree, input(None, Some(a), 0));
        assert_eq!(open(tree, ids), [true, false]);
        // A pointer that arrives takes over after its delay.
        run(&mut previews, tree, input(Some(b), Some(a), 10));
        run(&mut previews, tree, input(Some(b), Some(a), 610));
        assert_eq!(open(tree, ids), [false, true]);
        // New focus wins over the parked pointer, and stays on a later turn.
        run(&mut previews, tree, input(Some(b), None, 620));
        run(&mut previews, tree, input(Some(b), Some(a), 630));
        run(&mut previews, tree, input(Some(b), Some(a), 2_000));
        assert_eq!(open(tree, ids), [true, false]);
    }

    #[test]
    fn a_trigger_focused_by_a_pointer_previews_on_hover_only() {
        let mut app = Mikui::new().child(Tooltip::description(Button::new("A"), "Tip"));
        let a = hover_triggers(app.tree())[0];
        let tree = app.tree_mut();
        let mut previews = Previews::default();
        let pressed = PreviewInput {
            ring: None,
            ..input(None, Some(a), 0)
        };

        assert_eq!(run(&mut previews, tree, pressed), (false, None));
        assert!(!super::super::expanded(tree, a));
    }

    #[test]
    fn a_trigger_the_host_does_not_allow_waits_for_nothing() {
        let mut app = Mikui::new().child(Tooltip::description(Button::new("A"), "Tip"));
        let a = hover_triggers(app.tree())[0];
        let mut previews = Previews::default();

        let result = previews.drive(app.tree_mut(), input(Some(a), None, 0), |_, _| false);

        assert_eq!(result, (false, None));
    }

    #[test]
    fn a_preview_leaves_a_card_that_a_press_holds_open() {
        let card = |label: &str| {
            HoverCard::with_trigger(Button::new(label))
                .open_on_press(true)
                .content("Body")
        };
        let mut app = Mikui::new()
            .child(card("Held"))
            .child(Tooltip::description(Button::new("Tip"), "Tip"))
            .child(card("Other"));
        let triggers = hover_triggers(app.tree());
        let [held, tip, other] = [triggers[0], triggers[1], triggers[2]];
        let tree = app.tree_mut();
        let mut previews = Previews::default();
        super::super::activate(tree, held, VIEWPORT);
        assert!(hover_anchor_pinned(tree, held));

        run(&mut previews, tree, input(Some(tip), None, 0));
        run(&mut previews, tree, input(Some(tip), None, 600));
        assert_eq!(open(tree, [held, tip]), [true, true]);
        // An unpinned preview is still replaced by the next one.
        run(&mut previews, tree, input(Some(other), None, 610));
        run(&mut previews, tree, input(Some(other), None, 1_310));
        assert_eq!(open(tree, [tip, other]), [false, true]);
        assert_eq!(open(tree, [held, other]), [true, true]);
        // A press that opens another surface still closes what was held.
        dismiss_hover_anchor(tree, other);
        super::super::activate(tree, other, VIEWPORT);
        assert_eq!(open(tree, [held, other]), [false, true]);
    }

    #[test]
    fn a_preview_leaves_the_unpinned_card_around_a_held_one() {
        let inner = HoverCard::with_trigger(Button::new("Inner"))
            .open_on_press(true)
            .content("Body");
        let mut app = Mikui::new()
            .child(HoverCard::with_trigger(Button::new("Outer")).child(inner))
            .child(Tooltip::description(Button::new("Tip"), "Tip"));
        let label = |tree: &AppTree, id: NodeId| match &tree.get(id).unwrap().kind {
            NodeKind::Button(props) => props.label.clone(),
            _ => String::new(),
        };
        let find = |name: &str| {
            let tree = app.tree();
            let found = hover_triggers(tree)
                .into_iter()
                .find(|&id| label(tree, id) == name);
            found.expect(name)
        };
        let [outer, inner, tip] = [find("Outer"), find("Inner"), find("Tip")];
        let tree = app.tree_mut();
        let mut previews = Previews::default();
        run(&mut previews, tree, input(Some(outer), None, 0));
        run(&mut previews, tree, input(Some(outer), None, 700));
        super::super::activate(tree, inner, VIEWPORT);
        assert_eq!(open(tree, [outer, inner]), [true, true]);

        // Keyboard focus opens a description at once, before the outer card's
        // own delay to close ends.
        run(&mut previews, tree, input(Some(outer), Some(tip), 800));
        assert_eq!(open(tree, [inner, tip]), [true, true]);
        assert_eq!(open(tree, [outer, tip]), [true, true]);

        // A pointer that rests there: the outer card's delay to close ends
        // first. It holds a pressed card, so it stays.
        for at in [900, 1_200, 1_500, 2_100] {
            run(&mut previews, tree, input(Some(tip), None, at));
        }
        assert_eq!(open(tree, [inner, tip]), [true, true]);
        assert_eq!(open(tree, [outer, tip]), [true, true]);

        // Once nothing in it is held, it closes as before.
        dismiss_hover_anchor(tree, inner);
        run(&mut previews, tree, input(None, None, 2_200));
        run(&mut previews, tree, input(None, None, 2_600));
        assert_eq!(open(tree, [outer, inner]), [false, false]);
    }

    #[test]
    fn a_hovered_group_still_replaces_the_one_a_press_holds() {
        use crate::components::{NavigationMenu, NavigationMenuGroup, NavigationMenuLink};
        let group = |name: &str| {
            NavigationMenuGroup::new(name).links([NavigationMenuLink::new("Link", "#x")])
        };
        let mut app = Mikui::new().child(
            NavigationMenu::new("Site")
                .group(group("A"))
                .group(group("B")),
        );
        let ids @ [a, b] = two_triggers(&app);
        let tree = app.tree_mut();
        let mut previews = Previews::default();
        super::super::activate(tree, a, VIEWPORT);
        assert_eq!(open(tree, ids), [true, false]);

        run(&mut previews, tree, input(Some(b), None, 0));
        run(&mut previews, tree, input(Some(b), None, 1_000));

        assert_eq!(open(tree, ids), [false, true]);
    }
}
