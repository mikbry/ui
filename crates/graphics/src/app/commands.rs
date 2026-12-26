//! Copy and Select all, as the keyboard shortcuts and the platform's commands
//! both run them.

use mikui_core::components::command::{self, CommandKey};
use mikui_core::components::textarea;
use mikui_runtime::{NodeId, NodeKind, TextFieldKind};

use super::WgpuApp;

#[cfg(all(target_os = "macos", feature = "appkit-host"))]
mod appkit;

impl WgpuApp {
    /// What a copy writes: the selected range of the focused field, else the
    /// selected text. Nothing for a password.
    pub(super) fn text_for_copy(&mut self) -> Option<String> {
        if let Some(text) = self.copy_focused_editable_selection() {
            return (!self.password_focused()).then_some(text);
        }
        self.text_to_copy()
    }

    fn password_focused(&self) -> bool {
        let Some(core) = &self.core else { return false };
        let core = core.borrow();
        let tree = core.tree();
        matches!(
            tree.focused_text_field().and_then(|id| tree.get(id)).map(|node| &node.kind),
            Some(NodeKind::TextField(field)) if field.kind == TextFieldKind::Password
        )
    }

    /// Select all of the focused text field. `false` without an enabled one.
    pub(super) fn select_all_text_field(&mut self) -> bool {
        let Some(core) = &self.core else { return false };
        let (id, mut state) = {
            let core = core.borrow();
            let tree = core.tree();
            let Some(id) = tree.focused_text_field() else {
                return false;
            };
            let Some(NodeKind::TextField(field)) = tree.get(id).map(|node| &node.kind) else {
                return false;
            };
            if field.disabled {
                return false;
            }
            let state = crate::text_edit::TextEditState::from_parts(
                field.value.clone(),
                field.caret,
                field.anchor,
            );
            (id, state)
        };
        state.select_all();
        core.borrow_mut().tree_mut().edit_text_field(
            id,
            state.text(),
            state.caret(),
            state.anchor(),
        );
        self.fire_action_reports();
        self.restart_caret_blink();
        true
    }

    /// Select all of the focused textarea. `false` without an enabled one.
    pub(super) fn select_all_textarea(&mut self) -> bool {
        let Some(core) = &self.core else { return false };
        let Some(id) = self.focused_textarea() else {
            return false;
        };
        textarea::edit(core.borrow_mut().tree_mut(), id, |state| state.select_all());
        self.restart_caret_blink();
        true
    }

    fn focused_textarea(&self) -> Option<NodeId> {
        let core = self.core.as_ref()?.borrow();
        let tree = core.tree();
        let id = tree.focused_text_field()?;
        match &tree.get(id)?.kind {
            NodeKind::Custom { type_name, props }
                if type_name == "textarea" && props["disabled"] != true =>
            {
                Some(id)
            }
            _ => None,
        }
    }

    /// Select all of the focused command query. `false` without one.
    pub(super) fn select_all_command_query(&mut self) -> bool {
        let Some(core) = &self.core else { return false };
        let Some(id) = self.interaction.focused_node else {
            return false;
        };
        let changed =
            command::apply_query_key(core.borrow_mut().tree_mut(), id, CommandKey::SelectAll);
        if changed == Some(true) {
            self.restart_caret_blink();
        }
        changed.unwrap_or(false)
    }
}
