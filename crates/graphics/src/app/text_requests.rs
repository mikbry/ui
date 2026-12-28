//! A write of assistive technology into an editor of the app. Every host that
//! takes such writes makes them here, so that the same rules hold.

use mikui_core::components::view_input::EditorProjection;
use mikui_core::components::ViewUpdate;
use mikui_core::text_access::{
    add_selection, edit_text, editor_state, remove_selection, replace_range, select_range,
    ShownText, TextAccess, TextAccessOutcome, TextUnit,
};
use mikui_runtime::NodeId;

use super::WgpuApp;

/// What a client asks of an editor. No `Debug`, as it holds a text.
#[derive(Clone, Copy)]
pub(super) enum TextWrite<'a> {
    /// Replace the whole text.
    SetValue(&'a str),
    /// Type over the selection, or insert at the caret.
    ReplaceSelection(&'a str),
    /// Select a range, counted as the platform does. A password's client
    /// counts its bullets, whatever unit it names.
    Select {
        location: usize,
        length: usize,
        unit: TextUnit,
    },
    /// `Select`, unless there is a selection by then.
    // AT-SPI alone asks for this and the next.
    #[cfg_attr(
        not(any(test, all(target_os = "linux", feature = "linux-accessibility"))),
        allow(dead_code)
    )]
    AddSelection {
        location: usize,
        length: usize,
        unit: TextUnit,
    },
    /// Collapse the selection that there is by then to its caret.
    #[cfg_attr(
        not(any(test, all(target_os = "linux", feature = "linux-accessibility"))),
        allow(dead_code)
    )]
    RemoveSelection,
    /// Replace a range, counted as for `Select`, as one write.
    // Only a host's queue asks for it, and the AppKit host has none.
    #[cfg_attr(
        not(any(
            test,
            all(target_os = "windows", feature = "windows-accessibility"),
            all(target_os = "linux", feature = "linux-accessibility")
        )),
        allow(dead_code)
    )]
    ReplaceRange {
        start: usize,
        end: usize,
        text: &'a str,
        unit: TextUnit,
    },
}

impl WgpuApp {
    /// Make `write` on the editor `node` as the user's edit, then report and
    /// sync as after a key. The focus does not move. `false`, with nothing
    /// changed, when the editor may not take it.
    pub(super) fn write_editor_text(&mut self, node: NodeId, write: TextWrite<'_>) -> bool {
        self.bind_interaction();
        // Only an editor with a Focus route: nothing is written behind a modal,
        // also one that opened after the client read the tree.
        if !self.focus_order().contains(&node) {
            return false;
        }
        let Some(core) = self.core.clone() else {
            return false;
        };
        let text = |core: &mikui_core::components::Mikui| {
            editor_state(core.tree(), node).map(|state| state.value)
        };
        let before = text(&core.borrow());
        let outcome = {
            let mut core = core.borrow_mut();
            let tree = core.tree_mut();
            match write {
                TextWrite::SetValue(text) => edit_text(tree, node, TextAccess::SetValue(text)),
                TextWrite::ReplaceSelection(text) => {
                    edit_text(tree, node, TextAccess::ReplaceSelection(text))
                }
                TextWrite::Select {
                    location,
                    length,
                    unit,
                } => select_range(tree, node, location, length, unit),
                TextWrite::AddSelection {
                    location,
                    length,
                    unit,
                } => add_selection(tree, node, location, length, unit),
                TextWrite::RemoveSelection => remove_selection(tree, node),
                TextWrite::ReplaceRange {
                    start,
                    end,
                    text,
                    unit,
                } => replace_range(tree, node, start, end, text, unit),
            }
        };
        match outcome {
            // A held write is shown and reported at the composition's end.
            Ok(TextAccessOutcome::Changed) => {}
            Ok(_) => return true,
            Err(_) => return false,
        }
        let after = text(&core.borrow());
        if before != after {
            if let Some(ShownText::Text(text)) = &after {
                self.filter_written_combobox(node, text);
            }
            self.sync_written_projection(node);
        }
        self.fire_action_reports();
        self.restart_caret_blink();
        self.request_redraw();
        true
    }

    /// A view that shows the editor's text elsewhere, such as the slots of a
    /// one-time code, reports the change from its own update.
    fn sync_written_projection(&mut self, editor: NodeId) {
        let Some(core) = &self.core else { return };
        let notify = {
            let mut core = core.borrow_mut();
            let tree = core.tree_mut();
            let parent = |id| tree.get(id).and_then(|node| node.parent);
            let root = std::iter::successors(parent(editor), |&id| parent(id)).find(|&id| {
                tree.binding::<EditorProjection>(id)
                    .is_some_and(|projection| projection.editor == editor)
            });
            let Some(root) = root else { return };
            ViewUpdate::refresh(tree, root);
            EditorProjection::take_notification(tree, root)
        };
        // The app's handler runs with no borrow of the tree.
        if let Some(notify) = notify {
            notify();
        }
    }
}

#[cfg(test)]
mod tests;
