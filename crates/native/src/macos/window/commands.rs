//! The platform's Copy and Select all commands for an owned window.
//!
//! macOS sends `copy:` and `selectAll:` down the responder chain, from a menu,
//! a service or another program. The window is the end of that chain for every
//! view in it, so it takes what no view before it answers. A command is
//! recorded here and the owner of the content takes it in a turn of the
//! window's loop, which the standalone loop gives at once.
use super::{
    class, class_addMethod, from_objc_bool, sel, send0, to_objc_bool, window_events, AppKitWindow,
    Events, Id, ObjcBool, Sel,
};
use std::panic::{catch_unwind, AssertUnwindSafe};

/// A command that the platform sent to an owned window.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[non_exhaustive]
pub enum AppKitCommand {
    Copy,
    SelectAll,
}

#[derive(Default)]
pub(super) struct Commands {
    attached: bool,
    copy: bool,
    select_all: bool,
    pending: Vec<AppKitCommand>,
}

/// Exclusive lease on the commands of an owned window. While it lives, the
/// window records the commands it receives and its menu items are enabled as
/// [Self::set_available] last said. Without it both items are disabled.
///
/// A command that AppKit takes from a menu reaches the window without passing
/// through its `sendEvent:`. Before the next event is dispatched, the owner has
/// to [take](Self::take) it, apply it after the input that came before it, and
/// set the availability again: the next key may be the shortcut of an item that
/// the command enables. Under [AppKitApplication::run](super::AppKitApplication::run)
/// the callback gets [AppKitEvent::AfterDispatch](super::AppKitEvent::AfterDispatch)
/// for this as soon as the command arrives. A command that arrives while the
/// callback or the window's `sendEvent:` is running is kept for the next turn,
/// which may be [AppKitEvent::BeforeDispatch](super::AppKitEvent::BeforeDispatch):
/// take it there before the input of that event. A host with a loop of its own
/// gets no turn from the window, and has to give the owner one before it lets
/// AppKit dispatch the next event.
pub struct AppKitCommandAttachment<'window> {
    window: &'window AppKitWindow,
}

impl AppKitWindow {
    /// Lease the window's commands. `None` for a closed window, or while
    /// another lease lives.
    pub fn attach_commands(&self) -> Option<AppKitCommandAttachment<'_>> {
        let mut commands = self.events.commands.borrow_mut();
        if self.is_closed() || commands.attached {
            return None;
        }
        commands.attached = true;
        Some(AppKitCommandAttachment { window: self })
    }
}

impl AppKitCommandAttachment<'_> {
    /// The commands received since the last call, oldest first. Each is given
    /// once. Nothing for a closed window.
    pub fn take(&self) -> Vec<AppKitCommand> {
        let pending = std::mem::take(&mut self.window.events.commands.borrow_mut().pending);
        if self.window.is_closed() {
            Vec::new()
        } else {
            pending
        }
    }

    /// Whether a command is waiting to be taken.
    pub fn has_pending_commands(&self) -> bool {
        !self.window.is_closed() && !self.window.events.commands.borrow().pending.is_empty()
    }

    /// Whether a menu item for each command is enabled. AppKit asks
    /// synchronously and is answered with these.
    pub fn set_available(&self, copy: bool, select_all: bool) {
        let mut commands = self.window.events.commands.borrow_mut();
        commands.copy = copy;
        commands.select_all = select_all;
    }
}

impl Drop for AppKitCommandAttachment<'_> {
    fn drop(&mut self) {
        *self.window.events.commands.borrow_mut() = Commands::default();
    }
}

impl Events {
    /// Returns whether a command now waits.
    fn request_command(&self, command: AppKitCommand) -> bool {
        let mut commands = self.commands.borrow_mut();
        if self.closed.get() || !commands.attached {
            return false;
        }
        // A repeat before the owner's turn would do the same again.
        if commands.pending.last() != Some(&command) {
            commands.pending.push(command);
        }
        self.redraw.set(true);
        true
    }

    fn command_available(&self, command: AppKitCommand) -> bool {
        let commands = self.commands.borrow();
        !self.closed.get()
            && match command {
                AppKitCommand::Copy => commands.copy,
                AppKitCommand::SelectAll => commands.select_all,
            }
    }
}

fn request(window: Id, command: AppKitCommand) {
    let _ = catch_unwind(AssertUnwindSafe(|| {
        let Some(events) = window_events(window) else {
            return;
        };
        // Inside `sendEvent:` the turn after dispatch comes before the next
        // event, and a turn now would change the editor under its own key.
        if events.request_command(command) && events.sending.get() == 0 {
            // No borrow of the commands is held. The driver takes no turn
            // inside its own callback, and the command then stays.
            unsafe { super::application::dispatch(window, None) };
        }
    }));
}

extern "C" fn copy(window: Id, _: Sel, _sender: Id) {
    request(window, AppKitCommand::Copy);
}

extern "C" fn select_all(window: Id, _: Sel, _sender: Id) {
    request(window, AppKitCommand::SelectAll);
}

/// `validateMenuItem:` and `validateUserInterfaceItem:`. Items with another
/// action keep NSWindow's own answer.
unsafe extern "C" fn validate(window: Id, selector: Sel, item: Id) -> ObjcBool {
    let action: Sel = send0(item, sel("action"));
    let command = if action == sel("copy:") {
        AppKitCommand::Copy
    } else if action == sel("selectAll:") {
        AppKitCommand::SelectAll
    } else {
        #[repr(C)]
        struct Super {
            receiver: Id,
            class: Id,
        }
        extern "C" {
            fn objc_msgSendSuper();
        }
        let parent = Super {
            receiver: window,
            class: class("NSWindow"),
        };
        let send: unsafe extern "C" fn(*const Super, Sel, Id) -> ObjcBool =
            std::mem::transmute(objc_msgSendSuper as *const ());
        return send(&parent, selector, item);
    };
    to_objc_bool(
        catch_unwind(AssertUnwindSafe(|| {
            window_events(window).is_some_and(|events| events.command_available(command))
        }))
        .unwrap_or(false),
    )
}

/// Add the commands to the class of an owned window, before it is registered.
pub(super) unsafe fn add_methods(window: Id) {
    #[cfg(target_arch = "aarch64")]
    let validation = c"B@:@";
    #[cfg(target_arch = "x86_64")]
    let validation = c"c@:@";
    for (selector, implementation, encoding) in [
        ("copy:", copy as *const (), c"v@:@"),
        ("selectAll:", select_all as *const (), c"v@:@"),
        ("validateMenuItem:", validate as *const (), validation),
        (
            "validateUserInterfaceItem:",
            validate as *const (),
            validation,
        ),
    ] {
        assert!(from_objc_bool(class_addMethod(
            window,
            sel(selector),
            implementation.cast(),
            encoding.as_ptr(),
        )));
    }
}
