//! A clipboard call that ends while the window's tree is not in place: its
//! result is kept, the loop is woken, and the host applies it with the tree
//! lent, to the tree and the field it was made for.

use std::cell::{Cell, RefCell};
use std::collections::VecDeque;
use std::sync::Weak;

use mikui_core::platform::{WakeHandle, WindowId};

use super::*;

type Focus = (Option<NodeId>, Option<NodeId>);

/// A call that is being made. Ids and values can repeat in another tree or
/// field, so it holds those it was made for.
pub(super) struct Call {
    window: WindowId,
    tree: Option<Weak<()>>,
    focus: Focus,
}

/// A call that has ended and waits for the window's tree.
pub(super) struct Finished {
    call: Call,
    apply: Box<dyn FnOnce()>,
}

#[derive(Default)]
pub(super) struct Inbox {
    finished: RefCell<VecDeque<Finished>>,
    /// The call is being made, so its caller applies what ends now.
    pub(super) calling: Cell<bool>,
}

impl Inbox {
    /// Keep the result of `call`, which `apply` puts in place.
    pub(super) fn push(&self, call: Call, apply: Box<dyn FnOnce()>, wake: &WakeHandle) {
        self.finished
            .borrow_mut()
            .push_back(Finished { call, apply });
        if !self.calling.get() {
            // Fails only once the loop is gone, with nothing left to change.
            let _ = wake.wake();
        }
    }

    pub(super) fn take(&self, window: WindowId) -> Option<Finished> {
        let mut finished = self.finished.borrow_mut();
        let index = finished.iter().position(|end| end.call.window == window)?;
        finished.remove(index)
    }
}

impl WgpuApp {
    /// A clipboard call made now, with the window's tree in place.
    pub(super) fn clipboard_call(&self, window: WindowId) -> Call {
        Call {
            window,
            tree: self.tree_identity(),
            focus: self.focus(),
        }
    }

    fn focus(&self) -> Focus {
        let field = self
            .core
            .as_ref()
            .and_then(|core| core.borrow().tree().focused_text_field());
        (self.interaction.focused_node, field)
    }

    /// Apply a result that was kept. Says whether it changed what is shown,
    /// which the caller has a frame drawn for.
    pub(super) fn apply_finished(&mut self, finished: Finished) -> bool {
        let Finished { call, apply } = finished;
        // A composition owns the field until it commits.
        let same_tree = call
            .tree
            .zip(self.tree_identity())
            .is_some_and(|(then, now)| then.ptr_eq(&now));
        if !same_tree || call.focus != self.focus() || self.preedit.is_some() {
            return false;
        }
        let before = (self.edited(), self.tree_is_dirty());
        apply();
        self.drain_pending_caret_blink_restart();
        // A handler run by the change may have asked for the theme toggle.
        self.finish_local_action(Default::default());
        // A handler may put the value back, which only the tree's mark shows.
        let changed = self.edited() != before.0 || (!before.1 && self.tree_is_dirty());
        if changed {
            self.rebuild_scene_from_tree();
        }
        changed
    }

    fn tree_is_dirty(&self) -> bool {
        self.core
            .as_ref()
            .is_some_and(|core| core.borrow().tree().is_dirty())
    }

    /// What a clipboard call can change.
    fn edited(&self) -> (Option<FocusedEditableSnapshot>, Option<String>) {
        let Some(core) = &self.core else {
            return Default::default();
        };
        let code = self
            .interaction
            .focused_node
            .and_then(|id| otp_value(core, id));
        (focused_editable_snapshot(core), code)
    }
}

/// The same rule for a host whose clipboard is the caller's [`PlatformHost`],
/// and that has no outbox.
///
/// [`PlatformHost`]: mikui_core::platform::PlatformHost
#[cfg(all(target_os = "macos", feature = "appkit-host"))]
mod keeping {
    use mikui_core::error::MikuiError;
    use mikui_core::platform::{PlatformHost, ShareRequest};

    use super::*;

    /// Where the late results of one window go.
    #[derive(Clone)]
    pub(crate) struct Later {
        window: WindowId,
        wake: WakeHandle,
        inbox: Rc<Inbox>,
    }

    /// One use of the clipboard host.
    struct Keeping {
        host: Rc<dyn PlatformHost>,
        later: Later,
        tree: Option<Weak<()>>,
        focus: Focus,
    }

    impl Keeping {
        /// The callback the host gets. What it answers during the call is
        /// applied by it as it is; a later answer is kept.
        fn completion<T: 'static>(
            &self,
            during: &Rc<Cell<bool>>,
            done: Box<dyn FnOnce(T)>,
        ) -> Box<dyn FnOnce(T)> {
            let during = Rc::clone(during);
            let later = self.later.clone();
            let call = Call {
                window: later.window,
                tree: self.tree.clone(),
                focus: self.focus,
            };
            Box::new(move |result| {
                if during.get() {
                    done(result);
                } else {
                    let apply = Box::new(move || done(result));
                    later.inbox.push(call, apply, &later.wake);
                }
            })
        }
    }

    impl PlatformHost for Keeping {
        fn copy_to_clipboard(&self, text: &str) -> Result<(), MikuiError> {
            self.host.copy_to_clipboard(text)
        }

        fn copy_to_clipboard_then(
            &self,
            text: &str,
            done: Box<dyn FnOnce(Result<(), MikuiError>)>,
        ) {
            let during = Rc::new(Cell::new(true));
            let done = self.completion(&during, done);
            self.host.copy_to_clipboard_then(text, done);
            during.set(false);
        }

        fn paste_from_clipboard(&self, done: Box<dyn FnOnce(Result<String, MikuiError>)>) {
            let during = Rc::new(Cell::new(true));
            let done = self.completion(&during, done);
            self.host.paste_from_clipboard(done);
            during.set(false);
        }

        fn share(&self, request: ShareRequest) -> Result<(), MikuiError> {
            self.host.share(request)
        }
    }

    impl WgpuApp {
        /// Keep the clipboard results that come later, for
        /// [`Self::apply_late_clipboard`].
        pub(crate) fn keep_late_clipboard(&mut self, window: WindowId, wake: WakeHandle) {
            self.later = Some(Later {
                window,
                wake,
                inbox: Rc::default(),
            });
        }

        /// `host` as the window code uses it: its late answers are kept.
        pub(in crate::app) fn keeping(
            &self,
            later: &Later,
            host: Rc<dyn PlatformHost>,
        ) -> Rc<dyn PlatformHost> {
            Rc::new(Keeping {
                host,
                later: later.clone(),
                tree: self.tree_identity(),
                focus: self.focus(),
            })
        }

        pub(crate) fn has_late_clipboard(&self) -> bool {
            self.later
                .as_ref()
                .is_some_and(|later| !later.inbox.finished.borrow().is_empty())
        }

        /// Apply the results that were kept, with the window's tree in place.
        /// Says whether that changed what is shown.
        pub(crate) fn apply_late_clipboard(&mut self) -> bool {
            let Some(later) = self.later.clone() else {
                return false;
            };
            let mut changed = false;
            while let Some(finished) = later.inbox.take(later.window) {
                changed |= self.apply_finished(finished);
            }
            changed
        }
    }
}

#[cfg(all(target_os = "macos", feature = "appkit-host"))]
pub(super) use keeping::Later;
