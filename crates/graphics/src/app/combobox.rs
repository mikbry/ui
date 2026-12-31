//! Native projection of the shared Combobox. The model stays on the custom
//! node. Its single retained editor participates in normal focus, selection,
//! clipboard and IME handling. Only committed changes reach the filter.

use crate::platform::{KeyCode, PhysicalKey};
use mikui_core::components::combobox::{self, Interaction, Snapshot, TYPE_NAME};
use mikui_core::geometry;
use mikui_core::overlay::{DismissOn, OverlayEntry, OverlayStack};
use mikui_runtime::{AppTree, Node, NodeId, NodeKind};

use super::WgpuApp;
use crate::scroll::{ScrollState, WheelDelta};
use crate::Point;

mod popup;
#[cfg(native_shell)]
pub(super) use popup::PopupRow;
use popup::{Popup, Press};

pub(super) fn snapshot(node: &Node) -> Option<Snapshot> {
    match &node.kind {
        NodeKind::Custom { type_name, props } if type_name == TYPE_NAME => {
            Snapshot::from_props(props)
        }
        _ => None,
    }
}

pub(super) fn owner(tree: &AppTree, editor: NodeId) -> Option<(NodeId, Snapshot)> {
    let field = tree.get(editor)?;
    if !matches!(field.kind, NodeKind::TextField(_)) {
        return None;
    }
    let node = tree.get(field.parent?)?;
    Some((node.id, snapshot(node)?))
}

fn display(state: &Snapshot) -> &str {
    state.display()
}

// The AppKit focus stays on this single editor while it is on screen, so the
// result feedback and the highlighted row are also read out as its help.
#[cfg(all(target_os = "macos", feature = "appkit-host"))]
pub(super) fn accessibility_help(state: &Snapshot, value: &str) -> String {
    let model = &state.model;
    if !model.is_open() {
        return if value.is_empty() {
            state.placeholder.clone()
        } else {
            value.to_owned()
        };
    }
    if let Some(i) = model
        .selected_index()
        .filter(|&i| model.is_item_visible(i) && !model.is_item_disabled(i))
    {
        let active = model.items()[i].label();
        if value.is_empty() {
            active.to_owned()
        } else {
            format!("{value} · {active}")
        }
    } else if (0..model.len()).any(|i| model.is_item_visible(i)) {
        "No enabled options".to_owned()
    } else {
        state.empty_message.clone()
    }
}

fn project(tree: &mut AppTree, editor: NodeId, state: &Snapshot, select: bool) {
    let Some(NodeKind::TextField(field)) = tree.get(editor).map(|node| &node.kind) else {
        return;
    };
    // This runs for every frame. The old text must not be held for the end of
    // a composition; the frame after it projects.
    if tree.is_composing(editor) {
        tree.set_text_field_presentation(editor, &state.placeholder, state.disabled);
        return;
    }
    let text = display(state);
    let (caret, anchor) = if select {
        (text.len(), Some(0))
    } else if field.value == text {
        (field.caret, field.anchor)
    } else {
        (text.len(), None)
    };
    tree.set_text_field_state(
        editor,
        text,
        caret,
        anchor,
        &state.placeholder,
        state.disabled,
    );
}

#[derive(Default)]
pub(super) struct Comboboxes {
    // Comparing with the last projected string separates real edits (including
    // paste and IME commit) from selection motion and host-side model updates.
    editing: Option<(NodeId, String)>,
    // An editor without focus whose list a tool's write opened, and the focus
    // at that time. It is no `editing` one: keys stay with the focused control.
    // One list is open at a time: this one, or else the editing one's.
    written: Option<(NodeId, Option<NodeId>)>,
    pub(super) overlay: OverlayStack,
    popup: Option<Popup>,
    scroll: ScrollState,
    reveal: bool,
    // The place of the highlight among the rows, as last painted.
    highlight: Option<usize>,
    // A cancelled or inert popup press still owns its matching release.
    pub(super) press: Option<Press>,
}

/// The list on screen: its editor, its rectangle, and each painted row.
pub(super) type PaintedList<'a> = (NodeId, crate::Rect, &'a [(Option<usize>, crate::Rect)]);

impl Comboboxes {
    #[allow(dead_code)] // Read where an accessibility host is compiled.
    pub(super) fn painted_list(&self) -> Option<PaintedList<'_>> {
        let popup = self.popup.as_ref()?;
        Some((popup.editor, popup.rect, &popup.painted))
    }

    /// The place in the scene of the list [`Self::painted_list`] names.
    #[allow(dead_code)] // Read where an accessibility host is compiled.
    pub(super) fn painted_at(&self) -> Option<usize> {
        self.popup.as_ref().map(|popup| popup.at)
    }
}

#[cfg(test)]
impl Comboboxes {
    pub(super) fn measure_popup(&self) -> Vec<(String, crate::Rect)> {
        self.popup.as_ref().map(|p| p.measure()).unwrap_or_default()
    }
}

impl WgpuApp {
    pub(super) fn prepare_comboboxes(&mut self) {
        if !self.registry.as_ref().is_some_and(|r| r.combobox_geometry) {
            return;
        }
        let Some(core) = &self.core else { return };
        let mut core = core.borrow_mut();
        let tree = core.tree_mut();
        let controls: Vec<_> = tree
            .nodes()
            .filter_map(|node| Some((node.id, snapshot(node)?)))
            .collect();
        let last = self.comboboxes.editing.take();
        let mut blur = false;
        for (id, mut state) in controls {
            let editor = match tree.get(id).unwrap().children.as_slice() {
                [] => {
                    let editor = tree
                        .push_text_field(id, "", "", "", false, false, None)
                        .expect("static editor class");
                    // The view has no such child, and must not remove it.
                    tree.set_added_by_renderer(editor);
                    editor
                }
                [field] => *field,
                _ => continue,
            };
            let composing = tree.is_composing(editor);
            // A program's text that a composition's end showed is not typing.
            let held = (!composing)
                .then(|| tree.take_shown_held_text(editor))
                .flatten();
            let Some(NodeKind::TextField(field)) = tree.get(editor).map(|node| &node.kind) else {
                continue;
            };
            let focused = tree.focused_text_field() == Some(editor);
            let editing = focused
                && !state.disabled
                && self.sidebar_allows(tree, editor)
                && !tree.is_hidden_at_viewport(editor, self.scene.viewport.width)
                && mikui_core::components::alert_dialog::open_trigger_ids(tree).is_empty();
            blur |= focused && !editing;
            let previous = last.as_ref().filter(|(node, _)| *node == editor);
            let written = !editing
                && self.comboboxes.written == Some((editor, self.interaction.focused_node))
                && state.model.is_open()
                && !state.disabled
                && self.sidebar_allows(tree, editor)
                && !tree.is_hidden_at_viewport(editor, self.scene.viewport.width)
                && mikui_core::components::alert_dialog::open_trigger_ids(tree).is_empty();
            if !written && self.comboboxes.written.is_some_and(|(id, _)| id == editor) {
                self.comboboxes.written = None;
            }
            // The composing text filters after the end, against the text that
            // was projected before it.
            if composing && editing {
            } else if editing
                && previous.is_some_and(|(_, text)| text != &field.value)
                && held.as_ref() != Some(&field.value)
            {
                let text = field.value.clone();
                if let Some((filtered, _)) =
                    combobox::interact(tree, id, Interaction::Filter(&text))
                {
                    state = filtered;
                    self.comboboxes.reveal = true;
                }
            } else if !editing && !written && state.model.is_open() {
                // Disabled nodes reject all interactions, including Dismiss.
                if state.disabled {
                    if let NodeKind::Custom { props, .. } = &tree.get(id).unwrap().kind {
                        let mut closed = props.clone();
                        closed["open"] = false.into();
                        tree.set_custom_props(id, &closed);
                    }
                    state.model.close();
                } else if let Some((closed, _)) = combobox::interact(tree, id, Interaction::Dismiss)
                {
                    state = closed;
                }
            }
            project(
                tree,
                editor,
                &state,
                editing && previous.is_none() && !state.model.is_open(),
            );
            if editing {
                let shown = previous.filter(|_| composing);
                let shown = shown.map_or(display(&state), |(_, shown)| shown);
                self.comboboxes.editing = Some((editor, shown.to_owned()));
            }
        }
        let removed = last.is_some_and(|(id, _)| {
            self.interaction.focused_node == Some(id) && tree.get(id).is_none()
        });
        // The focused editor's list opened, by a key or by typing.
        if let (Some((written, _)), Some((editing, _))) =
            (self.comboboxes.written, &self.comboboxes.editing)
        {
            if owner(tree, *editing).is_some_and(|(_, state)| state.model.is_open()) {
                if let Some((id, _)) = owner(tree, written) {
                    if let Some((closed, _)) = combobox::interact(tree, id, Interaction::Dismiss) {
                        project(tree, written, &closed, false);
                    }
                }
                self.comboboxes.written = None;
            }
        }
        drop(core);
        if removed {
            self.set_focused_node(None);
        }
        if blur {
            self.blur_focused_text_field();
            // The blur ends a composition that kept the list as it was.
            if self.preedit.is_some() {
                self.sync_native_text_field_ime();
                self.prepare_comboboxes();
            }
        }
    }

    fn interact_combobox(&mut self, editor: NodeId, interaction: Interaction<'_>) -> bool {
        let Some(core) = &self.core else { return false };
        let action = {
            let mut core = core.borrow_mut();
            let tree = core.tree_mut();
            let Some((id, before)) = owner(tree, editor) else {
                return false;
            };
            let focused = tree.focused_text_field() == Some(editor);
            let written = self.comboboxes.written == Some((editor, self.interaction.focused_node));
            if !(focused || written)
                || before.disabled
                || !self.sidebar_allows(tree, editor)
                || tree.is_hidden_at_viewport(editor, self.scene.viewport.width)
                || !mikui_core::components::alert_dialog::open_trigger_ids(tree).is_empty()
            {
                return false;
            }
            let Some((state, action)) = combobox::interact(tree, id, interaction) else {
                return false;
            };
            let closed = !state.model.is_open();
            project(tree, editor, &state, closed);
            if focused && !tree.is_composing(editor) {
                self.comboboxes.editing = Some((editor, display(&state).to_owned()));
            }
            self.comboboxes.reveal = true;
            if closed {
                self.comboboxes.overlay.pop();
                self.comboboxes.popup = None;
            }
            action
        };
        if let Some(action) = action {
            self.fire_action_id(action);
        }
        true
    }

    /// Filter for a text that a tool wrote, as for typing. The editor need
    /// not have the focus.
    #[cfg(any(
        all(target_os = "macos", feature = "appkit-host"),
        all(target_os = "windows", feature = "windows-accessibility"),
        all(target_os = "linux", feature = "linux-accessibility"),
        all(test, not(target_arch = "wasm32"))
    ))]
    pub(super) fn filter_written_combobox(&mut self, editor: NodeId, text: &str) {
        if !self.is_combobox_editor(editor) {
            return;
        }
        let focused = self
            .core
            .as_ref()
            .is_some_and(|core| core.borrow().tree().focused_text_field() == Some(editor));
        if !focused {
            // The list of the focused editor makes room for this one.
            if let Some(editing) = self.comboboxes.editing.as_ref().map(|(id, _)| *id) {
                self.interact_combobox(editing, Interaction::Dismiss);
            }
        }
        self.comboboxes.written = (!focused).then_some((editor, self.interaction.focused_node));
        if !self.interact_combobox(editor, Interaction::Filter(text)) {
            self.comboboxes.written = None;
        }
    }

    #[cfg(any(
        all(target_os = "macos", feature = "appkit-host"),
        all(target_os = "windows", feature = "windows-accessibility"),
        all(target_os = "linux", feature = "linux-accessibility"),
        all(test, not(target_arch = "wasm32"))
    ))]
    pub(super) fn is_combobox_editor(&self, node: NodeId) -> bool {
        self.core
            .as_ref()
            .is_some_and(|core| owner(core.borrow().tree(), node).is_some())
    }

    /// Choose an option of the open list, or only move the highlight to it. A
    /// composition owns the editor, as it does for the keyboard and the pointer.
    #[cfg(any(
        all(target_os = "macos", feature = "appkit-host"),
        all(target_os = "windows", feature = "windows-accessibility"),
        all(target_os = "linux", feature = "linux-accessibility"),
        all(test, not(target_arch = "wasm32"))
    ))]
    pub(super) fn choose_combobox_option(
        &mut self,
        editor: NodeId,
        index: usize,
        press: bool,
    ) -> bool {
        if self.preedit.is_some() {
            return false;
        }
        if press {
            return self.interact_combobox(editor, Interaction::Choose(index));
        }
        let usable = self.core.as_ref().is_some_and(|core| {
            owner(core.borrow().tree(), editor).is_some_and(|(_, state)| {
                state.model.is_open()
                    && state.model.is_item_visible(index)
                    && !state.model.is_item_disabled(index)
            })
        });
        usable && self.interact_combobox(editor, Interaction::Highlight(index))
    }

    pub(super) fn combobox_key(&mut self, key: PhysicalKey, repeat: bool, synthetic: bool) -> bool {
        let Some(&(editor, _)) = self.comboboxes.editing.as_ref() else {
            return false;
        };
        if synthetic || self.preedit.is_some() {
            return true;
        }
        if self.shift_held || self.ctrl_held || self.cmd_held || self.alt_held {
            return false;
        }
        let interaction = match key {
            PhysicalKey::Code(KeyCode::ArrowDown) => Interaction::Next,
            PhysicalKey::Code(KeyCode::ArrowUp) => Interaction::Previous,
            PhysicalKey::Code(KeyCode::Enter | KeyCode::NumpadEnter) if !repeat => {
                // The overlay may be of a list that a write opened elsewhere.
                if self.comboboxes.overlay.top().and_then(|list| list.trigger) != Some(editor) {
                    Interaction::Open
                } else {
                    Interaction::Confirm
                }
            }
            _ => return false,
        };
        self.interact_combobox(editor, interaction)
    }

    pub(super) fn open_combobox(&mut self, editor: NodeId) -> bool {
        if !self.registry.as_ref().is_some_and(|r| r.combobox_geometry) {
            return false;
        }
        self.interact_combobox(editor, Interaction::Open)
    }

    pub(super) fn dismiss_combobox(&mut self) -> bool {
        let Some(editor) = self
            .comboboxes
            .overlay
            .top()
            .and_then(|entry| entry.trigger)
        else {
            return false;
        };
        self.interact_combobox(editor, Interaction::Dismiss)
    }

    pub(super) fn blur_combobox(&mut self) -> bool {
        let written = self.comboboxes.written.map(|(editor, _)| editor);
        let dismissed =
            written.is_some_and(|editor| self.interact_combobox(editor, Interaction::Dismiss));
        self.comboboxes.written = None;
        if self.comboboxes.editing.is_none() {
            return dismissed;
        }
        self.cancel_pending_gestures();
        self.dismiss_combobox();
        self.blur_focused_text_field();
        true
    }

    /// Whether an open Combobox popup paints over `cursor`. Popup rows sit
    /// above every page control, so the page must not claim a press there.
    pub(super) fn over_combobox_popup(&self, cursor: Point) -> bool {
        self.comboboxes
            .popup
            .as_ref()
            .is_some_and(|popup| crate::types::rect_contains(popup.rect, cursor))
    }

    /// The row of an open popup at `cursor`, as it is now.
    #[cfg(native_shell)]
    pub(super) fn combobox_row(&self, cursor: Point) -> Option<PopupRow> {
        self.comboboxes.popup.as_ref()?.identified_row(cursor)
    }

    pub(super) fn combobox_press(&mut self, cursor: Point, had_preedit: bool) -> bool {
        self.comboboxes.press = None;
        let Some(popup) = &self.comboboxes.popup else {
            return false;
        };
        if crate::types::rect_contains(popup.rect, cursor) {
            if had_preedit {
                // Consume the matching release even if the popup loses focus.
                self.cancel_pending_gestures();
            } else {
                self.pointer.cancel();
                self.comboboxes.press = Some(popup.press(cursor));
            }
            return true;
        }
        false
    }

    pub(super) fn combobox_outside_press(&mut self, cursor: Point) -> bool {
        !self.comboboxes.overlay.is_empty()
            && self.comboboxes.overlay.outside_press_dismisses(
                geometry::Point::new(cursor.x, cursor.y),
                crate::pointer::hit_test(&self.hit_tests, cursor).map(|hit| hit.node),
            )
            && self.dismiss_combobox()
    }

    pub(super) fn combobox_release(&mut self, cursor: Point) -> bool {
        let Some(press) = self.comboboxes.press.take() else {
            return false;
        };
        if self.preedit.is_some() {
            return true;
        }
        if let (Some(popup), Some(core)) = (&self.comboboxes.popup, &self.core) {
            let choice = popup.release(core.borrow().tree(), press, cursor);
            if let Some(index) = choice {
                self.interact_combobox(popup.editor, Interaction::Choose(index));
            }
        }
        true
    }

    pub(super) fn combobox_wheel(&mut self, cursor: Point, delta: WheelDelta) -> bool {
        let Some(popup) = &self.comboboxes.popup else {
            return false;
        };
        if !crate::types::rect_contains(popup.rect, cursor) {
            return false;
        }
        self.comboboxes.scroll.apply_wheel(delta, popup.row_height);
        true
    }

    pub(super) fn paint_combobox(&mut self) {
        let previous = self.comboboxes.overlay.pop();
        self.comboboxes.popup = None;
        let written = self.comboboxes.written.map(|(editor, _)| editor);
        let editing = self.comboboxes.editing.as_ref().map(|(editor, _)| *editor);
        let Some(editor) = written.or(editing) else {
            return;
        };
        let Some(core) = self.core.clone() else {
            return;
        };
        let core = core.borrow();
        let tree = core.tree();
        let Some((id, state)) = owner(tree, editor).filter(|(_, s)| s.model.is_open()) else {
            return;
        };
        // Preserve the keyboard dismissal scope even when a scroll ancestor
        // clips away the anchor. An invisible editor has no popup hit region.
        let anchor = self
            .hit_tests
            .iter()
            .find(|hit| hit.node == editor)
            .and_then(|hit| hit.visible_anchor(self.scene.viewport));
        let reveal = std::mem::take(&mut self.comboboxes.reveal)
            || previous.is_none_or(|entry| entry.node != id);
        let popup =
            anchor.and_then(|anchor| Popup::paint(self, tree, editor, anchor, &state, reveal));
        let rect = popup
            .as_ref()
            .map_or_else(geometry::Rect::default, |popup| {
                let rect = popup.rect;
                geometry::Rect::new(
                    geometry::Point::new(rect.origin.x, rect.origin.y),
                    geometry::Size::new(rect.size.width, rect.size.height),
                )
            });
        self.comboboxes.overlay.push(OverlayEntry {
            node: id,
            trigger: Some(editor),
            owned: vec![editor, id],
            modal: false,
            dismiss: DismissOn::popover(),
            rect,
        });
        self.comboboxes.popup = popup;
    }
}

#[cfg(test)]
#[cfg(winit_shell)]
mod tests;
