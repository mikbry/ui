//! The platform's commands on the owned AppKit window, and whether each would
//! do something now.

use mikui_core::text_selection::TextPosition;
use mikui_native::appkit::AppKitCommand;
use mikui_runtime::{NodeKind, TextFieldKind};

use super::WgpuApp;

impl WgpuApp {
    /// Run `command` as its keyboard shortcut would.
    pub(crate) fn run_command(&mut self, command: AppKitCommand) {
        self.bind_interaction();
        // A live composition owns the keyboard until it commits.
        if self.preedit.is_some() {
            return;
        }
        match command {
            AppKitCommand::Copy => {
                let Some(host) = self.clipboard_host() else {
                    return;
                };
                if let Some(text) = self.text_for_copy() {
                    let _ = host.copy_to_clipboard(&text);
                }
            }
            AppKitCommand::SelectAll => {
                let changed = if self.editor_focused() {
                    self.select_all_text_field()
                        || self.select_all_textarea()
                        || self.select_all_command_query()
                } else {
                    self.select_all_text().unwrap_or(false)
                };
                if changed {
                    self.request_redraw();
                }
            }
            _ => {}
        }
    }

    /// Whether a copy would write something, and whether Select all would
    /// select something. No row is built to answer.
    pub(crate) fn command_availability(&self) -> (bool, bool) {
        if self.preedit.is_some() {
            return (false, false);
        }
        (self.can_copy(), self.can_select_all())
    }

    fn can_copy(&self) -> bool {
        if self.clipboard_host().is_none() {
            return false;
        }
        let Some(core) = &self.core else { return false };
        let core = core.borrow();
        let tree = core.tree();
        // The range of the focused field comes first.
        let field = tree.focused_text_field().and_then(|id| tree.get(id));
        match field.map(|node| &node.kind) {
            Some(NodeKind::TextField(field))
                if !field.disabled && field.anchor.is_some_and(|a| a != field.caret) =>
            {
                return field.kind != TextFieldKind::Password;
            }
            Some(NodeKind::Custom { type_name, props })
                if type_name == "textarea"
                    && props["disabled"] != true
                    && props["anchor"].is_u64()
                    && props["anchor"] != props["caret"] =>
            {
                return true;
            }
            _ => {}
        }
        let Some(selection) = self.interaction.text_selection(tree) else {
            return false;
        };
        // Selected rows that are out of view have text that is not mounted.
        selection.anchor != selection.focus
            && (self.interaction.selected_ranges(tree).next().is_some()
                || [selection.anchor, selection.focus].iter().any(|end| {
                    let TextPosition::Row { area, row, .. } = *end else {
                        return false;
                    };
                    let mounted = tree.mounted_windowed_rows(area);
                    !mounted.iter().any(|&(index, _)| index == row)
                }))
    }

    fn can_select_all(&self) -> bool {
        if self.editor_focused() {
            return self.editor_has_text();
        }
        // Without selectable text there is nothing to look up.
        if !self.text_selection.has_texts() && self.interaction.text_selection.is_none() {
            return false;
        }
        let Some(container) = self.select_all_container() else {
            return false;
        };
        self.core.as_ref().is_some_and(|core| {
            self.interaction
                .can_select_all(core.borrow().tree(), container)
        })
    }

    fn editor_has_text(&self) -> bool {
        let Some(core) = &self.core else { return false };
        let core = core.borrow();
        let tree = core.tree();
        let filled = |value: &serde_json::Value| value.as_str().is_some_and(|v| !v.is_empty());
        let field = tree.focused_text_field().and_then(|id| tree.get(id));
        let field = match field.map(|node| &node.kind) {
            Some(NodeKind::TextField(field)) => !field.disabled && !field.value.is_empty(),
            Some(NodeKind::Custom { type_name, props }) if type_name == "textarea" => {
                props["disabled"] != true && filled(&props["value"])
            }
            _ => false,
        };
        let query = self.interaction.focused_node.and_then(|id| tree.get(id));
        field
            || matches!(
                query.map(|node| &node.kind),
                Some(NodeKind::Custom { type_name, props })
                    if type_name == "command_query" && filled(&props["query"])
            )
    }
}
