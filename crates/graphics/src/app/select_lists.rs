//! What the native window and the application shell do for a Select's own
//! list, around [`crate::select_host`].

use super::{KeyCode, PhysicalKey, WgpuApp};
use crate::select_host::{self, ListFrame, Press};
use crate::types::Point;
use mikui_core::components::overlay::Input;
use mikui_core::components::select;
use mikui_runtime::{AppTree, NodeId};
use std::rc::Rc;
use std::time::{Duration, Instant};

macro_rules! frame {
    ($app:ident) => {
        ListFrame {
            layouts: &$app.layouts,
            offsets: &mut $app.interaction.scroll_offsets,
            content_lens: &$app.scroll_content_lens,
        }
    };
}

impl WgpuApp {
    fn list_now(&self) -> f64 {
        self.clock
            .now()
            .saturating_duration_since(self.list_epoch)
            .as_secs_f64()
            * 1000.
    }

    fn with_tree<T>(&mut self, run: impl FnOnce(&mut Self, &mut AppTree) -> T) -> Option<T> {
        let core = Rc::clone(self.core.as_ref()?);
        let mut core = core.borrow_mut();
        Some(run(self, core.tree_mut()))
    }

    /// The open list's trigger and panel.
    pub(super) fn open_list(&self) -> Option<(NodeId, NodeId)> {
        let core = self.core.as_ref()?.borrow();
        select_host::open_list(core.tree(), &self.layouts)
    }

    pub(super) fn over_open_list(&self, cursor: Point) -> bool {
        self.core
            .as_ref()
            .is_some_and(|core| select_host::over_list(core.borrow().tree(), &self.layouts, cursor))
    }

    /// A primary press. `Some` when it went no further than the list.
    pub(super) fn list_press(&mut self, cursor: Point) -> Option<bool> {
        let hit = crate::pointer::hit_test(&self.hit_tests, cursor).map(|hit| hit.node);
        // A press beside an open list only closes it, also where a dialog
        // takes the outside presses for itself.
        if let Some((open, _)) = self.open_list() {
            let beside = !self.over_open_list(cursor)
                && self.core.as_ref().is_some_and(|core| {
                    let core = core.borrow();
                    hit.and_then(|hit| select::list_trigger(core.tree(), hit)) != Some(open)
                });
            if beside {
                return Some(self.route_anchored_input(open, Input::Key("Escape")));
            }
        }
        let now = self.list_now();
        let touch = self.finger_presses();
        let press = self
            .with_tree(|app, tree| app.lists.press(tree, hit, cursor, &frame!(app), now, touch))?;
        match press {
            Press::Pass => None,
            Press::Consumed => Some(false),
            Press::Activate(trigger) => {
                let changed = self.route_anchored_input(trigger, Input::Activate);
                let now = self.list_now();
                self.lists.shown(now);
                Some(changed)
            }
        }
    }

    /// A press on the open list's scrollbar thumb drags it, ahead of the
    /// list's own press. It reaches no option.
    pub(super) fn list_thumb_press(&mut self, cursor: Point) -> bool {
        let began = self.over_open_list(cursor) && self.begin_thumb_drag(cursor, true);
        if began {
            self.lists.cancel();
        }
        began
    }

    fn dragging_list_thumb(&self) -> bool {
        self.scroll_drag.as_ref().is_some_and(|(id, _)| {
            self.core
                .as_ref()
                .is_some_and(|core| select_host::is_list_viewport(core.borrow().tree(), *id))
        })
    }

    /// A release of a press the list holds.
    pub(super) fn list_release(&mut self, cursor: Point) -> Option<bool> {
        if self.dragging_list_thumb() {
            self.scroll_drag = None;
            return Some(false);
        }
        if !self.lists.holding() {
            return None;
        }
        let open = self.open_list();
        let hit = crate::pointer::hit_test(&self.hit_tests, cursor).map(|hit| hit.node);
        let now = self.list_now();
        let action =
            self.with_tree(|app, tree| app.lists.release(tree, hit, cursor, &frame!(app), now))??;
        // A choice or a release outside closed it.
        let closed = open.filter(|_| self.open_list().is_none());
        if let Some((trigger, _)) = closed {
            self.finish_overlay_transition(Some(trigger));
        }
        if let Some(action) = action {
            self.fire_action_id(action);
        }
        Some(closed.is_some() || action.is_some())
    }

    /// The pointer moved. Returns whether the tree changed.
    pub(super) fn list_moved(&mut self, cursor: Point) -> bool {
        // A held thumb marks no item and leaves the mark that is there.
        if self.dragging_list_thumb() {
            return false;
        }
        let hit = crate::pointer::hit_test(&self.hit_tests, cursor).map(|hit| hit.node);
        let now = self.list_now();
        let focus = self
            .with_tree(|app, tree| app.lists.moved(tree, hit, cursor, &frame!(app), now))
            .flatten();
        if focus.is_none() || self.interaction.focused_node == focus {
            return false;
        }
        self.set_focused_node(focus);
        true
    }

    /// Step a list whose arrow is due.
    pub(super) fn list_tick(&mut self) -> bool {
        let now = self.list_now();
        self.with_tree(|app, tree| app.lists.tick(tree, &mut frame!(app), now))
            .unwrap_or(false)
    }

    pub(super) fn list_deadline(&self) -> Option<Instant> {
        self.lists
            .deadline()
            .map(|ms| self.list_epoch + Duration::from_secs_f64(ms / 1000.))
    }

    /// The wheel moved what was under the pointer.
    pub(super) fn list_wheeled(&mut self) {
        let focus = self
            .with_tree(|app, tree| app.lists.wheeled(tree))
            .flatten();
        if focus.is_some() {
            self.set_focused_node(focus);
        }
        self.list_scrolled();
    }

    /// An aligned list grows before its content moves.
    pub(super) fn list_scrolled(&mut self) {
        let Some((trigger, _)) = self.open_list() else {
            return;
        };
        self.with_tree(|app, tree| select_host::scrolled(tree, trigger, &mut frame!(app)));
    }

    /// Show `node` by scrolling its list alone. `false` if it is in no list.
    pub(super) fn list_reveal(&mut self, node: NodeId) -> bool {
        self.with_tree(|app, tree| select_host::reveal(tree, node, &mut frame!(app)))
            .unwrap_or(false)
    }

    pub(super) fn list_resized(&mut self) {
        let closed = self.with_tree(|app, tree| select_host::resized(tree, &app.layouts));
        if let Some(Some(trigger)) = closed {
            self.finish_overlay_transition(Some(trigger));
        }
    }

    pub(super) fn close_list_on_escape(&mut self) -> bool {
        self.open_list()
            .is_some_and(|(_, panel)| self.route_anchored_input(panel, Input::Key("Escape")))
    }

    /// A key while the focus is on a Select or in its list. `None` leaves
    /// other elements to the caller.
    pub(super) fn list_key(
        &mut self,
        target: NodeId,
        code: PhysicalKey,
        text: Option<&str>,
        repeat: bool,
    ) -> Option<bool> {
        let trigger = select::list_trigger(self.core.as_ref()?.borrow().tree(), target)?;
        let open = self.open_list().is_some_and(|(at, _)| at == trigger);
        let key = match code {
            PhysicalKey::Code(KeyCode::Enter | KeyCode::NumpadEnter) => Some("Enter"),
            PhysicalKey::Code(KeyCode::Space) => Some(" "),
            PhysicalKey::Code(KeyCode::Escape) => Some("Escape"),
            PhysicalKey::Code(KeyCode::ArrowDown) => Some("ArrowDown"),
            PhysicalKey::Code(KeyCode::ArrowUp) => Some("ArrowUp"),
            PhysicalKey::Code(KeyCode::Home) => Some("Home"),
            PhysicalKey::Code(KeyCode::End) => Some("End"),
            // Shift+Tab from an open list stops at the trigger. The window's
            // Tab handler closes it and goes on from there otherwise.
            PhysicalKey::Code(KeyCode::Tab) if open && self.shift_held => Some("Escape"),
            PhysicalKey::Code(KeyCode::Tab) => return Some(false),
            _ => None,
        };
        if repeat && matches!(key, Some("Enter" | " " | "Escape")) {
            return Some(true);
        }
        // Escape is the caller's, which knows what else it may close.
        if key == Some("Escape") && code != PhysicalKey::Code(KeyCode::Tab) {
            return Some(false);
        }
        if let Some(text) = text.filter(|_| !matches!(key, Some("Enter"))) {
            let now = self.list_now();
            let found = self
                .with_tree(|_, tree| select_host::type_character(tree, target, text, now))
                .flatten();
            if let Some((action, focus)) = found {
                self.finish_overlay_transition(Some(focus));
                if let Some(action) = action {
                    self.fire_action_id(action);
                }
                return Some(true);
            }
        }
        let Some(key) = key else { return Some(false) };
        if !open && matches!(key, "Home" | "End") {
            return Some(false);
        }
        Some(self.route_anchored_input(target, Input::Key(key)))
    }
}

#[cfg(test)]
mod tests;
