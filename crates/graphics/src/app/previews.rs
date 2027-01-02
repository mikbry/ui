//! Timed previews in a native window: `Tooltip::description`,
//! `Tooltip::shortcut`, `HoverCard::with_trigger` and the Navigation Menu
//! component. The shared driver of `mikui_core::components::overlay` decides
//! what opens and closes, as on the canvas. A preview that hover or focus
//! shows is passive: it takes neither the focus nor a press.

use super::{overlays::contains_point, WgpuApp};
use crate::{
    types::Point,
    walker::hover_card::{anchor_in_viewport, viewport_hit_entry},
};
use mikui_core::components::overlay::{self, Input, Layer, PreviewInput, Previews};
use mikui_runtime::{AppTree, NodeId};
use std::time::Instant;

#[derive(Default)]
pub(super) struct PreviewState {
    pub(super) previews: Previews,
    /// The overlay entries last seen as passive previews.
    pub(super) roots: Vec<NodeId>,
    /// The timed trigger last under the pointer.
    pointer: Option<NodeId>,
    /// Where the driver's monotonic time starts.
    epoch: Option<Instant>,
}

pub(super) fn is_passive(tree: &AppTree, layer: &Layer) -> bool {
    overlay::passive_preview(tree, layer.trigger)
}

impl WgpuApp {
    /// The one idle turn of everything that hover or focus shows. Returns
    /// whether the scene must be rebuilt, and the next time to run again.
    pub(super) fn update_timed_surfaces(&mut self, now: Instant) -> (bool, Option<Instant>) {
        // The driver reconciles too, and would lose the focus repair.
        let reconciled = self.reconcile_overlays();
        let (preview_changed, preview_deadline) = self.update_previews(now);
        let (card_changed, card_deadline) = self.update_hover_cards(now);
        #[cfg(native_shell)]
        let (look_changed, look_deadline) = self.update_finger_look(now);
        #[cfg(not(native_shell))]
        let (look_changed, look_deadline) = (false, None);
        (
            reconciled || preview_changed || card_changed || look_changed,
            [preview_deadline, card_deadline, look_deadline]
                .into_iter()
                .flatten()
                .min(),
        )
    }

    fn update_previews(&mut self, now: Instant) -> (bool, Option<Instant>) {
        let Some(core) = self.core.clone() else {
            return (false, None);
        };
        let modal = self.has_open_alert_dialog();
        let epoch = *self.previews.epoch.get_or_insert(now);
        let mut previews = self.previews.previews;
        let mut core = core.borrow_mut();
        let tree = core.tree_mut();
        // As for the page's hover, a drag that selects text enters nothing.
        if !self.dragging_text() {
            self.previews.pointer = self.preview_pointer(tree);
        }
        let input = PreviewInput {
            pointer: self.previews.pointer,
            focus: self.interaction.focused_node,
            ring: self.interaction.ring_focus(tree),
            now: now.saturating_duration_since(epoch),
            viewport: self.overlay_bounds(),
        };
        let (changed, delay) = previews.drive(tree, input, |tree, trigger| {
            !modal
                && self.overlay_allows(tree, trigger)
                && self.sidebar_allows(tree, trigger)
                && anchor_in_viewport(
                    tree,
                    &self.hit_tests,
                    &self.layouts,
                    &self.scroll_viewports,
                    trigger,
                    self.scene.viewport,
                )
                .is_some()
        });
        self.previews.previews = previews;
        (changed, delay.and_then(|delay| now.checked_add(delay)))
    }

    /// The timed trigger under the pointer. A nested control wins over the
    /// containing panel; empty panel space still holds its own anchor open.
    fn preview_pointer(&self, tree: &AppTree) -> Option<NodeId> {
        let cursor = self
            .pointer
            .present_cursor(self.cursor_scale_factor())
            .filter(|_| !self.over_toast())?;
        let layers = self.overlay_layers(tree);
        let modal = layers.iter().rposition(|layer| layer.modal);
        let at = layers
            .iter()
            .rposition(|layer| contains_point(layer, cursor))
            .filter(|&index| modal.is_none_or(|modal| index >= modal));
        viewport_hit_entry(
            tree,
            &self.hit_tests,
            &self.layouts,
            &self.scroll_viewports,
            self.scene.viewport,
            cursor,
        )
        .map(|hit| hit.node)
        .filter(|&hit| {
            (modal.is_none() || at.is_some())
                && layers
                    .iter()
                    .rposition(|layer| overlay::contains(tree, layer.panel, hit))
                    == at
        })
        .and_then(|hit| overlay::hover_trigger_for(tree, hit))
        .or_else(|| overlay::hover_trigger_for(tree, layers[at?].panel))
    }

    /// Close every preview and cancel every delay: the window lost the input,
    /// or a modal took it. Returns whether a surface closed.
    pub(super) fn cancel_previews(&mut self) -> bool {
        let Some(core) = &self.core else { return false };
        let mut core = core.borrow_mut();
        let tree = core.tree_mut();
        let mut changed = false;
        for trigger in overlay::hover_triggers(tree) {
            changed |= overlay::dismiss_hover_anchor(tree, trigger);
        }
        changed
    }

    /// Close the passive previews, not the surfaces that a press holds open.
    pub(super) fn close_passive_previews(&mut self) {
        let Some(core) = &self.core else { return };
        let mut core = core.borrow_mut();
        let tree = core.tree_mut();
        for trigger in overlay::hover_triggers(tree) {
            if overlay::passive_preview(tree, trigger) && overlay::expanded(tree, trigger) {
                overlay::dismiss_hover_anchor(tree, trigger);
            }
        }
    }

    /// Cancel the delay of every preview that is not open yet. `pressed` keeps
    /// its own: what a press on a trigger does is the trigger's rule.
    pub(super) fn cancel_pending_previews(&mut self, pressed: Option<NodeId>) {
        let Some(core) = &self.core else { return };
        let mut core = core.borrow_mut();
        let tree = core.tree_mut();
        let kept = pressed.and_then(|hit| overlay::hover_trigger_for(tree, hit));
        for trigger in overlay::hover_triggers(tree) {
            if Some(trigger) != kept && !overlay::expanded(tree, trigger) {
                overlay::dismiss_hover_anchor(tree, trigger);
            }
        }
    }

    /// Escape with the focused Select open while a preview is in front: close
    /// the list and keep the focus on it.
    pub(super) fn close_select_beside_preview(&mut self) -> bool {
        let in_front = self.core.as_ref().is_some_and(|core| {
            let core = core.borrow();
            let tree = core.tree();
            self.overlay_layers(tree)
                .last()
                .is_some_and(|top| is_passive(tree, top))
        });
        if !in_front || !self.close_focused_open_select() {
            return false;
        }
        self.cancel_pending_gestures();
        // The trigger may be out of view once the list is gone.
        self.rebuild_scene_from_tree();
        if let Some(focused) = self.interaction.focused_node {
            self.scroll_into_view(focused);
        }
        true
    }

    /// Escape on the passive preview in front, as on the canvas: its own keys
    /// first, else close it and move the focus only out of its panel.
    pub(super) fn escape_preview(&mut self) -> bool {
        let Some(core) = self.core.clone() else {
            return false;
        };
        let (top, focus_in_panel, routed) = {
            let core = core.borrow();
            let tree = core.tree();
            let Some(top) = self
                .overlay_layers(tree)
                .pop()
                .filter(|top| is_passive(tree, top))
            else {
                return false;
            };
            let focus = self.interaction.focused_node;
            let in_panel = focus.is_some_and(|id| overlay::contains(tree, top.panel, id));
            let routed =
                focus.filter(|&id| (id == top.trigger || in_panel) && overlay::routed(tree, id));
            (top, in_panel, routed)
        };
        if routed.is_some_and(|id| self.route_anchored_input(id, Input::Key("Escape"))) {
            return true;
        }
        overlay::dismiss_hover_anchor(core.borrow_mut().tree_mut(), top.trigger);
        self.cancel_pending_gestures();
        if focus_in_panel {
            self.finish_overlay_transition(Some(top.trigger));
        }
        true
    }

    /// Close the passive previews that a press at `cursor` falls outside, the
    /// one in front first. Neither the focus nor the press is theirs.
    pub(super) fn press_outside_previews(&mut self, cursor: Point) -> bool {
        let Some(core) = self.core.clone() else {
            return false;
        };
        let hit = crate::pointer::hit_test(&self.hit_tests, cursor).map(|hit| hit.node);
        let mut changed = false;
        loop {
            let top = {
                let core = core.borrow();
                let tree = core.tree();
                self.overlay_layers(tree).pop().filter(|top| {
                    is_passive(tree, top)
                        && top.dismiss_outside
                        && !contains_point(top, cursor)
                        && hit.is_none_or(|hit| {
                            !overlay::contains(tree, top.trigger, hit)
                                && !overlay::contains(tree, top.panel, hit)
                        })
                })
            };
            let Some(top) = top else { break };
            if !overlay::dismiss_hover_anchor(core.borrow_mut().tree_mut(), top.trigger) {
                break;
            }
            changed = true;
        }
        changed
    }
}
