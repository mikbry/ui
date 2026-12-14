//! DOM Toast viewport, interactive rows and accessible announcements.
//!
//! Add [`ToastViewport`] to the component tree, then bind its retained ID
//! with [`crate::DomMount::bind_toast_viewport`]. Keep the mount alive and
//! use [`WebToastViewport`] for typed host actions and scheduled expiry.
//!
//! For a standalone announcer over an existing stack, use [`ToastAnnouncer`].
//! Mount before pushing notifications, then call [`ToastAnnouncer::sync`] after
//! host transitions. Keep one announcer per stack/mount. Existing unread active
//! entries are announced on the first connected sync; history is never replayed.
//! [`WebToastStack`] composes this announcer with mount-owned interactive rows.

use std::{cell::RefCell, rc::Rc};

pub use mikui_core::components::{ToastPlacement, ToastViewport};
pub use mikui_core::headless::toast::{ToastId, ToastStack, ToastTarget, ToastVariant};
use wasm_bindgen::JsValue;
use web_sys::Element;

mod rows;
pub use rows::{WebToastStack, WebToastViewport};

pub(crate) fn render(
    document: &web_sys::Document,
    tree: &mikui_runtime::AppTree,
    id: mikui_runtime::NodeId,
) -> Result<Element, JsValue> {
    ToastViewport::placement(tree, id)
        .ok_or_else(|| JsValue::from_str("Missing Toast viewport"))?;
    let root = document.create_element("div")?;
    root.set_class_name("mikui-toast-viewport");
    root.set_attribute("style", "position:absolute;pointer-events:none")?;
    Ok(root)
}

/// A polite, additions-only live log, separate from visible rows and history.
///
/// The caller owns the stack, transitions, expiry timers, and sync cadence.
/// No timer, listener, callback, focus movement, or motion is installed here.
/// Dropping this value removes its log without touching the parent or stack.
/// A new mount starts a new announcement lifetime. Disconnected syncs are
/// deferred until connected; they do not consume pending active IDs.
pub struct ToastAnnouncer {
    stack: Rc<RefCell<ToastStack>>,
    log: Element,
    entries: Vec<(ToastId, Element)>,
}

impl ToastAnnouncer {
    /// Append an initially empty live region. Call `sync` after mounting so
    /// assistive technology can observe additions to an established region.
    pub fn new(parent: &Element, stack: Rc<RefCell<ToastStack>>) -> Result<Self, JsValue> {
        let document = parent
            .owner_document()
            .ok_or_else(|| JsValue::from_str("Toast announcer requires a document"))?;
        let log = document.create_element("div")?;
        log.set_attribute("role", "log")?;
        log.set_attribute("aria-label", "Notifications")?;
        log.set_attribute("aria-live", "polite")?;
        log.set_attribute("aria-relevant", "additions")?;
        log.set_attribute("aria-atomic", "false")?;
        // Visually hidden, but retained in the accessibility tree. No motion
        // means reduced motion never alters host deadlines or announcement order.
        log.set_attribute("style", "position:absolute;width:1px;height:1px;padding:0;margin:-1px;overflow:hidden;clip-path:inset(50%);white-space:nowrap;border:0;animation:none;transition:none")?;
        parent.append_child(&log)?;
        Ok(Self {
            stack,
            log,
            entries: Vec::new(),
        })
    }

    /// Announce newly observed unread active IDs in push order. Read/minimise
    /// changes and repeated syncs never rewrite an existing entry. Removed IDs
    /// are pruned silently, bounding retained DOM to the active stack size.
    pub fn sync(&mut self) -> Result<(), JsValue> {
        for entry in self.reconcile()? {
            entry.remove();
        }
        Ok(())
    }

    // Return obsolete nodes so the interactive owner can release its
    // projection borrow before removal dispatches synchronous host callbacks.
    fn reconcile(&mut self) -> Result<Vec<Element>, JsValue> {
        if !self.log.is_connected() {
            return Ok(Vec::new());
        }
        let stack = self.stack.borrow();
        let document = self.log.owner_document().unwrap();
        for toast in stack.active() {
            if self.entries.iter().any(|(id, _)| *id == toast.id) {
                continue;
            }
            let entry = document.create_element("div")?;
            if !toast.read {
                let severity = match toast.variant {
                    ToastVariant::Success => "Success",
                    ToastVariant::Warning => "Warning",
                    ToastVariant::Destructive => "Error",
                    _ => "Information",
                };
                entry.set_text_content(Some(&format!("{severity}: {}", toast.message)));
                self.log.append_child(&entry)?;
            }
            // Remember read IDs too, without adding them to the live region.
            self.entries.push((toast.id, entry));
        }
        Ok(self
            .entries
            .extract_if(.., |(id, _)| {
                !stack.active().iter().any(|toast| toast.id == *id)
            })
            .map(|(_, entry)| entry)
            .collect())
    }
}

impl Drop for ToastAnnouncer {
    fn drop(&mut self) {
        self.log.remove();
    }
}
