//! Expose the named virtual editor on the canvas's real DOM focus stop.

use super::CanvasApp;
use mikui_runtime::{tree_access_semantics, AccessRole, NodeId};
use wasm_bindgen::JsCast;
use web_sys::HtmlCanvasElement;

const ATTRIBUTES: [&str; 3] = ["role", "aria-label", "aria-multiline"];

#[derive(Default)]
pub(super) struct EditorSemantics {
    original: Option<(HtmlCanvasElement, [Option<String>; ATTRIBUTES.len()])>,
}

impl EditorSemantics {
    fn set(&mut self, canvas: &HtmlCanvasElement, name: &str, multiline: bool) {
        self.original.get_or_insert_with(|| {
            (
                canvas.clone(),
                ATTRIBUTES.map(|attribute| canvas.get_attribute(attribute)),
            )
        });
        for (attribute, value) in
            ATTRIBUTES
                .into_iter()
                .zip([Some("textbox"), Some(name), multiline.then_some("true")])
        {
            set_attribute(canvas, attribute, value);
        }
    }

    pub(super) fn clear(&mut self) {
        if let Some((canvas, original)) = self.original.take() {
            for (attribute, value) in ATTRIBUTES.into_iter().zip(original.iter()) {
                set_attribute(&canvas, attribute, value.as_deref());
            }
        }
    }
}

impl Drop for EditorSemantics {
    fn drop(&mut self) {
        self.clear();
    }
}

fn set_attribute(canvas: &HtmlCanvasElement, attribute: &str, value: Option<&str>) {
    if canvas.get_attribute(attribute).as_deref() != value {
        match value {
            Some(value) => {
                let _ = canvas.set_attribute(attribute, value);
            }
            None => {
                let _ = canvas.remove_attribute(attribute);
            }
        }
    }
}

impl CanvasApp {
    pub(super) fn sync_editor_semantics(&mut self) {
        let named = self
            .focused_node
            .and_then(|id| self.named_virtual_editor(id));
        if let Some((name, multiline)) = named {
            self.editor_semantics.set(&self.canvas, &name, multiline);
        } else {
            self.editor_semantics.clear();
        }
    }

    fn named_virtual_editor(&self, id: NodeId) -> Option<(String, bool)> {
        let active = self.canvas.owner_document()?.active_element()?;
        let tree = self.core.tree();
        let node = tree.get(id)?;
        if &active != self.canvas.unchecked_ref::<web_sys::Element>()
            || super::file_input::props(node).is_some()
        {
            return None;
        }
        mikui_runtime::explicit_accessible_name(tree, id)?;
        let semantics = tree_access_semantics(tree, node);
        if semantics.disabled
            || !matches!(semantics.role, AccessRole::TextField | AccessRole::Textarea)
        {
            return None;
        }
        Some((semantics.name?, semantics.role == AccessRole::Textarea))
    }
}
