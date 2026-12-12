//! Narrow retained DOM updates for ordinary [`crate::Mikui::mount`] owners.
//!
//! This slice of #296 patches plain leaf Text content explicitly. It does
//! not subscribe to arbitrary tree mutations or acknowledge the whole tree's
//! dirty bit. Worker delivery (#272), themes (#204), and custom component
//! projections (#597) keep their own contracts.

use mikui_runtime::{AppTree, NodeId, NodeKind};
use std::cell::{Ref, RefCell};
use std::collections::HashMap;
use std::rc::Rc;
use wasm_bindgen::JsValue;
use web_sys::Element;

type TextTargets = HashMap<NodeId, Element>;

struct Capture {
    owner: Rc<RefCell<AppTree>>,
    targets: TextTargets,
}

thread_local! {
    // Synchronous render instrumentation only; action dispatch never consults
    // this capture. Nested mounts restore the outer capture on exit.
    static TEXT_TARGETS: RefCell<Option<Capture>> = const { RefCell::new(None) };
}

pub(crate) fn record_plain_text(
    owner: &Rc<RefCell<AppTree>>,
    tree: &AppTree,
    id: NodeId,
    element: &Element,
) {
    if tree.get(id).is_some_and(|node| node.children.is_empty()) && tree.rich_text(id).is_none() {
        TEXT_TARGETS.with_borrow_mut(|targets| {
            if let Some(capture) = targets {
                if Rc::ptr_eq(&capture.owner, owner) {
                    capture.targets.insert(id, element.clone());
                }
            }
        });
    }
}

pub(crate) fn capture_text_targets<T>(
    owner: &Rc<RefCell<AppTree>>,
    render: impl FnOnce() -> T,
) -> (T, TextTargets) {
    struct Restore(Option<Capture>);
    impl Drop for Restore {
        fn drop(&mut self) {
            TEXT_TARGETS.with(|targets| targets.replace(self.0.take()));
        }
    }
    let _restore = Restore(TEXT_TARGETS.with(|targets| {
        targets.replace(Some(Capture {
            owner: owner.clone(),
            targets: HashMap::new(),
        }))
    }));
    let result = render();
    let targets = TEXT_TARGETS
        .with(|targets| targets.take())
        .map(|capture| capture.targets)
        .unwrap_or_default();
    (result, targets)
}

/// A mounted ordinary DOM tree, returned by [`crate::Mikui::mount`].
///
/// Dropping this owner removes its wrapper and disposes its render listeners
/// and subscriptions. Keep it alive while the UI is in use. [`crate::Mikui::run`]
/// retains the existing page-lifetime mounting behavior.
#[must_use = "Keep the mount owner alive while its DOM is in use"]
pub struct DomMount {
    owner: Rc<RefCell<AppTree>>,
    wrapper: Element,
    text_targets: TextTargets,
    dispose_on_drop: bool,
}

impl DomMount {
    pub(crate) fn new(
        owner: Rc<RefCell<AppTree>>,
        wrapper: Element,
        text_targets: TextTargets,
    ) -> Self {
        Self {
            owner,
            wrapper,
            text_targets,
            dispose_on_drop: true,
        }
    }

    /// The wrapper belonging to this mount alone.
    pub fn root(&self) -> &Element {
        &self.wrapper
    }

    /// Read the mounted tree, including generational IDs for update targets.
    pub fn tree(&self) -> Ref<'_, AppTree> {
        self.owner.borrow()
    }

    /// Change plain leaf Text content in the tree and its existing DOM element.
    ///
    /// Returns `false` for equal content. Missing/stale IDs, other node kinds,
    /// rich text, Text with children, and detached targets return an error
    /// before mutating the tree. Unrelated elements and their listeners are
    /// retained. This explicit update does not clear unrelated pending dirty
    /// state or rebuild custom component projections.
    pub fn set_text(&self, id: NodeId, content: &str) -> Result<bool, JsValue> {
        let mut tree = self.owner.borrow_mut();
        let node = tree
            .get(id)
            .ok_or_else(|| JsValue::from_str("Text update target is stale or missing"))?;
        if !matches!(node.kind, NodeKind::Text(_))
            || !node.children.is_empty()
            || tree.rich_text(id).is_some()
        {
            return Err(JsValue::from_str(
                "Only plain leaf Text updates are supported",
            ));
        }
        let element = self
            .text_targets
            .get(&id)
            .filter(|element| self.wrapper.is_connected() && self.wrapper.contains(Some(element)))
            .ok_or_else(|| JsValue::from_str("Text update target is no longer mounted"))?;
        let changed = tree.set_text(id, content);
        if changed {
            element.set_text_content(Some(content));
        }
        Ok(changed)
    }

    pub(crate) fn persist(mut self) {
        // render_tree's ordinary render scope owns the wrapper/listeners for
        // run() callers, just as before the retained handle was introduced.
        self.dispose_on_drop = false;
    }
}

impl Drop for DomMount {
    fn drop(&mut self) {
        if self.dispose_on_drop {
            crate::render::dispose_windowed_collections(&self.wrapper);
            self.wrapper.remove();
        }
    }
}
