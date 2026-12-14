use crate::utils::document;
use wasm_bindgen::prelude::*;
use web_sys::{Document, Element};

#[cfg(target_arch = "wasm32")]
thread_local! {
    // Rendering into an iframe must not keep its document alive after removal.
    static REDUCED_MOTION_DOCUMENTS: std::cell::RefCell<Vec<js_sys::WeakRef<Document>>> =
        const { std::cell::RefCell::new(Vec::new()) };
}

pub(crate) fn connect_reduced_motion(document: &Document) {
    #[cfg(target_arch = "wasm32")]
    {
        use mikui_runtime::animation::{observe_reduced_motion, reduced_motion};

        observe_reduced_motion(update_reduced_motion_documents);
        REDUCED_MOTION_DOCUMENTS.with_borrow_mut(|documents| {
            let mut registered = false;
            documents.retain(|reference| {
                let Some(existing) = reference.deref() else {
                    return false;
                };
                registered |= existing == *document;
                true
            });
            if !registered {
                documents.push(js_sys::WeakRef::new(document));
            }
        });
        update_reduced_motion_document(document, reduced_motion());
    }

    #[cfg(not(target_arch = "wasm32"))]
    let _ = document;
}

#[cfg(target_arch = "wasm32")]
fn update_reduced_motion_documents(enabled: bool) {
    let documents = REDUCED_MOTION_DOCUMENTS.with_borrow_mut(|references| {
        let mut documents = Vec::with_capacity(references.len());
        references.retain(|reference| {
            let Some(document) = reference.deref() else {
                return false;
            };
            documents.push(document);
            true
        });
        documents
    });
    for document in documents {
        update_reduced_motion_document(&document, enabled);
    }
}

#[cfg(target_arch = "wasm32")]
fn update_reduced_motion_document(document: &Document, enabled: bool) {
    if let Some(root) = document.document_element() {
        let _ = root.toggle_attribute_with_force("data-mikui-reduced-motion", enabled);
    }
}

pub struct WebRenderer {
    root: Element,
}

impl WebRenderer {
    pub fn new(root_id: &str) -> Result<Self, JsValue> {
        let document = document();
        let root = document.get_element_by_id(root_id).ok_or_else(|| {
            JsValue::from_str(&format!("Element with id '{}' not found", root_id))
        })?;

        connect_reduced_motion(&document);
        Ok(Self { root })
    }

    pub fn root(&self) -> &Element {
        &self.root
    }

    /// Clear the current light-DOM children. The root's own shadow tree and
    /// new siblings mounted by synchronous host callbacks stay live.
    pub fn clear(&self) {
        let children = self.root.child_nodes();
        let snapshot: Vec<_> = (0..children.length())
            .filter_map(|i| children.item(i))
            .collect();
        for child in snapshot {
            let element = child.dyn_ref::<Element>();
            let still_here = || child.parent_element().as_ref() == Some(&self.root);
            // An earlier sibling's blur may have moved this child. Returning
            // focus during disposal can move it again before removeChild.
            if still_here() {
                if let Some(element) = element {
                    crate::render::dispose_windowed_collections(element);
                }
                if still_here() {
                    let _ = self.root.remove_child(&child);
                }
            }
            // Retire mounts created during removal, including when a callback
            // detached the child itself. Leave reparented live trees alone.
            if let Some(element) = element.filter(|el| !el.is_connected()) {
                crate::render::dispose_windowed_collections(element);
            }
        }
    }

    /// An explicit replacement owns the whole light DOM, including any
    /// intervening mount created by a focus-return handler during disposal.
    pub(crate) fn clear_for_mount(&self) {
        self.clear();
        while self.root.has_child_nodes() {
            self.clear();
        }
    }

    pub fn append_child(&self, child: &Element) -> Result<(), JsValue> {
        self.root.append_child(child)?;
        Ok(())
    }
}
