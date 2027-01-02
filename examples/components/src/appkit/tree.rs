//! `MIKUI_APPKIT=tree`: write what the accessibility elements of one component
//! answer to `MIKUI_APPKIT_TREE_PATH`, then close the window. What is read,
//! when and after which steps is `tests/accessibility_tree/rest.rs`, which
//! `tests/accessibility_tree.rs` runs.

use super::rest::{self, Next, Rest};
use mikui_native::appkit::{AppKitInput, AppKitWindow};
use std::path::PathBuf;

/// Tall enough that neither pane is clipped, which `Host` checks.
const SIZE: [f64; 2] = [900.0, 2200.0];

pub(super) struct Dump(Rest);

impl Dump {
    pub(super) fn new(path: PathBuf, window: &AppKitWindow) -> Self {
        window.__debug_assume_shown();
        crate::appkit::visible::report_visible(window);
        // SAFETY: on main, on a live window whose class `report_visible`
        // made for this process.
        Self(unsafe { Rest::new(path, window.as_raw().as_ptr(), SIZE) })
    }

    /// Whether the host passes this input on.
    pub(super) fn takes(&self, input: &AppKitInput) -> bool {
        self.0.sent_keys() && matches!(input, AppKitInput::Key { .. })
    }

    /// Read the tree of the frame just published. Returns the record of the
    /// steps and the tree once it rests after the last step.
    pub(super) fn observe(&mut self, window: &AppKitWindow) -> Result<Option<String>, String> {
        let size = window.content_view().metrics().logical_size;
        // SAFETY: on main, immediately after publishing the current view.
        let next = unsafe {
            self.0.observe(
                window.content_view().as_raw().as_ptr(),
                window.as_raw().as_ptr(),
                size,
                &mut |_| Err("this host has no step of its own".to_owned()),
            )?
        };
        match next {
            Next::Done(tree) => Ok(Some(tree)),
            Next::Again => {
                std::thread::sleep(rest::PAUSE);
                window.request_redraw();
                window.wake_for_retry();
                Ok(None)
            }
        }
    }

    pub(super) fn write(&self, tree: &str) -> std::io::Result<()> {
        self.0.write(tree)
    }
}
