//! Selecting ordinary text in a window: pointer, keyboard, clipboard and
//! cursor, for the winit and the AppKit paths.
//!
//! A press only remembers where a selection would start. It becomes a drag once
//! the pointer moved away from the press, and from then on it no longer
//! activates anything.

use std::{rc::Rc, time::Instant};

use mikui_core::components::{alert_dialog, view_input::EditorProjection};
use mikui_core::interaction::InteractionState;
use mikui_core::text_selection::{container_at, selection_container, TextPosition};
use mikui_runtime::{AppTree, NodeId, NodeKind};

use super::{
    retirement::{retiring, revision},
    WgpuApp,
};
use crate::platform::Key;
use crate::types::{rect_contains, Point};

/// What the held primary button is doing with the selectable text.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum TextGesture {
    /// A press that may still be a click or become a drag.
    Pending { container: NodeId, origin: Point },
    /// The pointer extends the selection.
    Dragging { container: NodeId },
    /// A word or line was selected: moves change nothing and the release
    /// only ends the press.
    Held,
}

/// What a press did with the selectable text.
#[derive(Default)]
pub(super) struct TextPress {
    /// Whether what is selected on screen changed.
    pub changed: bool,
    /// The press to remember for a double or triple click.
    pub counted: Option<(NodeId, Point, Instant, u8)>,
}

impl WgpuApp {
    /// The text side of a primary press that reached the page.
    pub(super) fn press_selectable_text(&mut self, cursor: Point, now: Instant) -> TextPress {
        let mut press = TextPress::default();
        // Without selectable text there is nothing to look up.
        if !self.text_selection.has_texts() && self.interaction.text_selection.is_none() {
            return press;
        }
        let found = self.text_at(cursor);
        let Some(container) = self.container_under(cursor, found.map(|(node, _)| node)) else {
            press.changed = self.drop_text_selection();
            return press;
        };
        self.text_selection.press_after_focus = true;
        self.refresh_selection();
        let extends = self.shift_held
            && self.core.as_ref().is_some_and(|core| {
                self.interaction
                    .text_selection(core.borrow().tree())
                    .is_some_and(|selection| selection.container == container)
            });
        if extends {
            self.text_gesture = Some(TextGesture::Dragging { container });
            press.changed = self.extend_text_selection(container, cursor);
            if self.dragging_text() {
                self.pointer.cancel();
                return press;
            }
            // Refused, as when the text at the anchor changed: an ordinary
            // press, and the first of a double click.
            self.text_gesture = None;
            self.last_press = None;
        }
        if let Some((node, offset)) = found {
            let count = self.press_click_count(Some(node), cursor, now);
            press.counted = Some((node, cursor, now, count));
            if count > 1 {
                // A first click has acted; this press must not act again.
                self.pointer.cancel();
                self.text_gesture = Some(TextGesture::Held);
                press.changed = self.change_text_selection(|selection, tree| {
                    if count == 2 {
                        selection.select_word(tree, node, offset);
                    } else {
                        selection.select_line(tree, node, offset);
                    }
                });
                return press;
            }
        }
        let Some(position) = self.text_position_in(container, cursor) else {
            press.changed = self.drop_text_selection();
            return press;
        };
        press.changed = self.change_text_selection(|selection, tree| {
            selection.set_text_selection(tree, container, position, position);
        });
        self.text_gesture = Some(TextGesture::Pending {
            container,
            origin: cursor,
        });
        press
    }

    /// The pointer moved with the primary button held. Returns whether the
    /// scene has to be rebuilt.
    pub(super) fn drag_selectable_text(&mut self, cursor: Point) -> bool {
        match self.text_gesture {
            Some(TextGesture::Pending { container, origin }) => {
                if (cursor.x - origin.x).abs() <= Self::DOUBLE_CLICK_RADIUS
                    && (cursor.y - origin.y).abs() <= Self::DOUBLE_CLICK_RADIUS
                {
                    return false;
                }
                // A drag is not a click, and no first click of a double one.
                self.pointer.cancel();
                self.last_press = None;
                self.text_gesture = Some(TextGesture::Dragging { container });
                let disarmed = self.update_armed_node();
                self.extend_text_selection(container, cursor) || disarmed
            }
            Some(TextGesture::Dragging { container }) => {
                self.extend_text_selection(container, cursor)
            }
            Some(TextGesture::Held) | None => false,
        }
    }

    /// A release that ends a drag, or a word or line press. `None` for any
    /// other release, which is then an ordinary click.
    pub(super) fn release_selectable_text(&mut self, cursor: Point) -> Option<bool> {
        self.drag_selectable_text(cursor);
        match self.text_gesture.take()? {
            TextGesture::Pending { .. } => None,
            TextGesture::Dragging { .. } | TextGesture::Held => {
                self.pointer.cancel();
                self.update_armed_node();
                // Hover and cursor were held still during the drag.
                self.update_hovered_node();
                self.update_cursor_icon();
                // The focus leaves a field, as on a click on empty space, so
                // that the copy shortcut means the text.
                self.sync_focused_node_on_click(None);
                self.handle_text_field_focus_click(None);
                Some(true)
            }
        }
    }

    pub(super) fn dragging_text(&self) -> bool {
        matches!(self.text_gesture, Some(TextGesture::Dragging { .. }))
    }

    /// Whether the release of the held button belongs to the selection.
    pub(super) fn owns_text_release(&self) -> bool {
        matches!(
            self.text_gesture,
            Some(TextGesture::Dragging { .. } | TextGesture::Held)
        )
    }

    /// Whether the pointer is over text that a press there would select.
    pub(super) fn over_selectable_text(&self, scale: f64) -> bool {
        if !self.text_selection.has_texts() {
            return false;
        }
        let Some(cursor) = self.pointer.present_cursor(scale) else {
            return false;
        };
        !self.over_text_popup(cursor) && self.text_at(cursor).is_some()
    }

    /// Whether a popup that takes the press first is at `cursor`.
    fn over_text_popup(&self, cursor: Point) -> bool {
        self.over_combobox_popup(cursor)
            || self.context_panel_at(cursor).is_some()
            || self.rich_menus.contains(cursor)
            || self.over_menubar(cursor)
    }

    /// A press that an open Dialog or AlertDialog keeps from everything else.
    /// On the selectable text of the dialog it still selects. `None` when it
    /// is not there.
    pub(super) fn press_dialog_text(&mut self, cursor: Point, now: Instant) -> Option<bool> {
        if !self.text_selection.has_texts() || self.over_text_popup(cursor) {
            return None;
        }
        let found = self.text_at(cursor);
        self.container_under(cursor, found.map(|(node, _)| node))?;
        let press = self.press_selectable_text(cursor, now);
        self.last_press = press.counted;
        Some(press.changed)
    }

    /// Whether the open modals let a selection be in `node`. `dialogs` are the
    /// triggers of the open dialogs; to find them the whole tree is visited, so
    /// a caller that asks for many nodes does it once.
    fn modal_allows_text(&self, tree: &AppTree, dialogs: &[NodeId], node: NodeId) -> bool {
        self.overlay_allows(tree, node)
            && (dialogs.is_empty()
                || alert_dialog::trigger_for(tree, node)
                    .is_some_and(|trigger| dialogs.contains(&trigger)))
    }

    pub(super) fn drop_text_selection(&mut self) -> bool {
        self.change_text_selection(|selection, _| selection.clear_text_selection())
    }

    /// Give way to a range selected in the focused field.
    pub(super) fn yield_text_selection(&mut self) {
        if let Some(core) = &self.core {
            self.interaction
                .yield_to_field_selection(core.borrow().tree());
        }
    }

    /// The selected text for the copy shortcut. A selected range of a focused
    /// field comes first.
    pub(super) fn text_to_copy(&mut self) -> Option<String> {
        if self.copy_focused_editable_selection().is_some() {
            return None;
        }
        self.refresh_selection();
        self.whole_selected_text()
    }

    /// All of the selected text. A selected row that is not mounted is built
    /// to be read and removed again. `None`, so that nothing is copied, when
    /// there is nothing to write, a row cannot be read, or the tree changes on the
    /// way.
    fn whole_selected_text(&mut self) -> Option<String> {
        let owner = Rc::clone(self.core.as_ref()?);
        let mut copy = self.interaction.complete_copy(owner.borrow().tree())?;
        // Reading a row leaves this as it is. A factory or a destructor that
        // edits the tree, the count included, moves it.
        let state = || {
            let core = owner.borrow();
            (core.tree().identity(), revision(core.tree()))
        };
        let (identity, before) = state();
        loop {
            // The tree is free between two rows, for the factory's payloads.
            let (step, _) = retiring(&owner, |tree| copy.step(tree));
            let (now_identity, now) = state();
            if !identity.ptr_eq(&now_identity) || now != before {
                eprintln!("mikui-graphics: nothing was copied: the tree changed during the copy");
                self.clear_retired_focus();
                self.redraw_window();
                return None;
            }
            match step {
                Ok(true) => {}
                // An empty text would replace what the clipboard holds.
                Ok(false) => return copy.finish().filter(|text| !text.is_empty()),
                Err(error) => {
                    eprintln!("mikui-graphics: nothing was copied: {error}");
                    return None;
                }
            }
        }
    }

    /// Select all for ordinary text. `None` when the key is another one, an
    /// editor keeps it, or there is no container to select.
    pub(super) fn try_select_all_text(&mut self, logical_key: &Key) -> Option<bool> {
        if !self.is_select_all_shortcut(logical_key) || self.editor_focused() {
            return None;
        }
        self.select_all_text()
    }

    /// Select all of the container of the focused node, or of the selection.
    /// `None` when there is no container to select.
    pub(super) fn select_all_text(&mut self) -> Option<bool> {
        let container = self.select_all_container()?;
        let mut selected = false;
        let changed = self.change_text_selection(|selection, tree| {
            selected = selection.select_all(tree, container);
        });
        selected.then_some(changed)
    }

    /// The container of the focused node, or of the selection: of the one that
    /// came last, a focus move or a press on text, else of the other.
    pub(super) fn select_all_container(&self) -> Option<NodeId> {
        let core = self.core.as_ref()?.borrow();
        let tree = core.tree();
        let dialogs = alert_dialog::open_trigger_ids(tree);
        let focused = self
            .interaction
            .focused_node
            .and_then(|node| selection_container(tree, node))
            .filter(|&container| self.modal_allows_text(tree, &dialogs, container));
        let selected = self
            .interaction
            .text_selection(tree)
            .map(|selection| selection.container)
            .filter(|&container| self.modal_allows_text(tree, &dialogs, container));
        if self.text_selection.press_after_focus {
            selected.or(focused)
        } else {
            focused.or(selected)
        }
    }

    pub(super) fn editor_focused(&self) -> bool {
        let Some(core) = &self.core else { return false };
        let core = core.borrow();
        let tree = core.tree();
        if tree.focused_text_field().is_some() {
            return true;
        }
        self.interaction.focused_node.is_some_and(|id| {
            tree.binding::<EditorProjection>(id).is_some()
                || matches!(
                    tree.get(id).map(|node| &node.kind),
                    Some(NodeKind::Custom { type_name, .. }) if matches!(
                        type_name.as_str(),
                        "textarea" | "command_query" | "input_otp"
                    )
                )
        })
    }

    /// End a selection whose text changed since the last walk, before its new
    /// text is taken for the selected one.
    fn refresh_selection(&mut self) {
        self.see_open_popovers();
        if let Some(core) = &self.core {
            self.interaction
                .refresh_text_selection(core.borrow().tree());
        }
    }

    /// A popover can open or close before the next frame.
    pub(super) fn see_open_popovers(&mut self) {
        self.interaction.open_popovers = self.popovers.panels().map(|parts| parts.panel).collect();
    }

    fn extend_text_selection(&mut self, container: NodeId, cursor: Point) -> bool {
        self.refresh_selection();
        let lasts = self.core.as_ref().is_some_and(|core| {
            let core = core.borrow();
            let tree = core.tree();
            let dialogs = alert_dialog::open_trigger_ids(tree);
            self.modal_allows_text(tree, &dialogs, container)
                && self
                    .interaction
                    .text_selection(tree)
                    .is_some_and(|selection| selection.container == container)
        });
        if !lasts {
            // Its selected text changed, or something now covers it. The rest
            // of the press does nothing.
            self.text_gesture = Some(TextGesture::Held);
            return false;
        }
        let Some(position) = self.text_position_in(container, cursor) else {
            return false;
        };
        let mut refused = false;
        let changed = self.change_text_selection(|selection, tree| {
            refused = !selection.extend(tree, position);
        });
        if refused {
            // The text at the anchor changed.
            self.text_gesture = Some(TextGesture::Held);
        }
        changed
    }

    /// Run `change` on the selection, and ask for a repaint when what is
    /// selected on screen is not what it was.
    fn change_text_selection(
        &mut self,
        change: impl FnOnce(&mut InteractionState, &mut AppTree),
    ) -> bool {
        let Some(core) = self.core.clone() else {
            return false;
        };
        self.see_open_popovers();
        let mut core = core.borrow_mut();
        let tree = core.tree_mut();
        let shown = |selection: &InteractionState, tree: &AppTree| {
            selection
                .text_selection(tree)
                .filter(|selection| selection.anchor != selection.focus)
                .map(|selection| (selection.container, selection.anchor, selection.focus))
        };
        let before = shown(&self.interaction, tree);
        let dirty = tree.is_dirty();
        change(&mut self.interaction, tree);
        // A change can also have cleared the range of a field.
        let changed = before != shown(&self.interaction, tree) || (!dirty && tree.is_dirty());
        self.tree_repaint |= changed;
        changed
    }

    /// The container that a press at `cursor` starts a selection in: that of
    /// the text there, else that of the node under an empty part of it.
    fn container_under(&self, cursor: Point, text: Option<NodeId>) -> Option<NodeId> {
        let core = self.core.as_ref()?.borrow();
        let tree = core.tree();
        let dialogs = alert_dialog::open_trigger_ids(tree);
        if !self.overlay_allows_point_beside(cursor, !dialogs.is_empty()) {
            return None;
        }
        if let Some(text) = text {
            return selection_container(tree, text);
        }
        let node = match crate::pointer::hit_entry(&self.hit_tests, cursor) {
            Some(hit) => hit.node,
            None => self.node_under(tree, &dialogs, cursor)?,
        };
        if !self.modal_allows_text(tree, &dialogs, node)
            || self.input_group_addon_target(node).is_some()
        {
            return None;
        }
        container_at(tree, node)
    }

    /// The node painted on top at `cursor`, for a point that no hit entry
    /// covers. An open modal hides the nodes around it.
    fn node_under(&self, tree: &AppTree, dialogs: &[NodeId], cursor: Point) -> Option<NodeId> {
        let ancestors = |id| std::iter::successors(tree.get(id), |node| tree.get(node.parent?));
        // A scroll area shows its content inside its own box only.
        let in_view = |id| {
            ancestors(id)
                .skip(1)
                .filter(|node| self.scroll_viewports.contains_key(&node.id))
                .all(|area| {
                    self.layouts
                        .iter()
                        .any(|layout| layout.node == area.id && rect_contains(layout.rect, cursor))
                })
        };
        let mut top: Option<NodeId> = None;
        // Children are listed before their parents, and later siblings later.
        for layout in &self.layouts {
            if rect_contains(layout.rect, cursor)
                && !top.is_some_and(|top| ancestors(top).any(|node| node.id == layout.node))
                && in_view(layout.node)
                && self.modal_allows_text(tree, dialogs, layout.node)
            {
                top = Some(layout.node);
            }
        }
        top
    }

    fn count_text_lookup(&self) {
        #[cfg(test)]
        self.text_lookups.set(self.text_lookups.get() + 1);
    }
}

impl WgpuApp {
    /// The topmost selectable text under `point`, in scene coordinates, and
    /// the start of the character there. `None` where something is over the text, or
    /// where an open overlay keeps the pointer from it.
    pub(crate) fn text_at(&self, point: Point) -> Option<(NodeId, usize)> {
        let core = self.core.as_ref()?.borrow();
        let tree = core.tree();
        let dialogs = alert_dialog::open_trigger_ids(tree);
        if !self.overlay_allows_point_beside(point, !dialogs.is_empty()) {
            return None;
        }
        self.count_text_lookup();
        self.text_selection
            .text_at(tree, self.text_system.as_ref(), &self.hit_tests, point)
            .filter(|&(node, _)| self.modal_allows_text(tree, &dialogs, node))
    }

    /// The position in `container` nearest to `point`, for a drag.
    pub(crate) fn text_position_in(&self, container: NodeId, point: Point) -> Option<TextPosition> {
        self.count_text_lookup();
        let core = self.core.as_ref()?.borrow();
        let bounds = self
            .layouts
            .iter()
            .find(|layout| layout.node == container)
            .map(|layout| layout.rect);
        self.text_selection.position_in(
            core.tree(),
            self.text_system.as_ref(),
            container,
            bounds,
            point,
        )
    }
}

#[cfg(test)]
#[path = "text_selection/tests.rs"]
mod tests;
