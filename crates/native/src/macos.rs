//! macOS backend: `NSMenu`/`NSMenuItem`/`NSStatusBar`/`NSStatusItem` built
//! through hand-written, raw Objective-C FFI. No `objc2`, no `objc`
//! crate, no `cacao` — just `objc_msgSend` (never called as a Rust
//! variadic function: each call site transmutes it to the exact
//! `extern "C" fn(Id, Sel, ..) -> R` signature that call needs, since a
//! variadic call would pass arguments on the wrong ABI path on arm64),
//! `objc_getClass`/`sel_registerName` for manual class/selector lookup,
//! and explicit `retain`/`release` message sends for manual memory
//! management.
//!
//! Every call here needs the AppKit framework linked in (the
//! `#[link(...)]` on the `extern "C"` block below does that) and the
//! real main thread (AppKit's own, not optional, requirement for
//! `NSApplication`/`NSMenu`/`NSStatusBar` — see [`assert_main_thread`]).

use std::collections::VecDeque;
use std::ffi::{c_char, c_void, CStr, CString};
use std::sync::{Mutex, OnceLock};

use crate::{Menu, MenuBar, MenuEntry, MenuItem, MenuItemId, Modifiers, StatusItem};

// ---------------------------------------------------------------------
// Raw runtime types
// ---------------------------------------------------------------------

/// An Objective-C object pointer (`id`). Used for classes too — a
/// `Class` responds to `objc_msgSend` exactly like any other object, so
/// there is no separate type for it here.
pub(crate) type Id = *mut c_void;
/// A registered selector (`SEL`), opaque beyond its pointer value.
pub(crate) type Sel = *const c_void;
#[allow(non_camel_case_types)]
type NSInteger = isize;
#[allow(non_camel_case_types)]
type NSUInteger = usize;
#[allow(non_camel_case_types)]
type CGFloat = f64;

pub(crate) mod input;
pub(crate) mod system_text;
pub(crate) mod window;

/// `BOOL`'s underlying representation differs by architecture: real C
/// `bool` (1 byte, `0`/`1`) on arm64, `signed char` on x86_64 (kept for
/// ABI compatibility with older 32-bit-era code) — see
/// `<objc/objc.h>`'s `OBJC_BOOL_IS_BOOL`. Every macOS target mikui builds
/// for today is 64-bit (there is no 32-bit macOS Rust target), so this
/// is the only split that matters.
#[cfg(target_arch = "aarch64")]
type ObjcBool = bool;
#[cfg(not(target_arch = "aarch64"))]
type ObjcBool = i8;

#[cfg(target_arch = "aarch64")]
fn to_objc_bool(value: bool) -> ObjcBool {
    value
}
#[cfg(not(target_arch = "aarch64"))]
fn to_objc_bool(value: bool) -> ObjcBool {
    value as i8
}

#[cfg(target_arch = "aarch64")]
fn from_objc_bool(value: ObjcBool) -> bool {
    value
}
#[cfg(not(target_arch = "aarch64"))]
fn from_objc_bool(value: ObjcBool) -> bool {
    value != 0
}

const NS_UTF8_STRING_ENCODING: NSUInteger = 4;
/// `NSControlStateValueOn`/`Off` (`NSMenuItem.state`).
const NS_CONTROL_STATE_VALUE_ON: NSInteger = 1;
const NS_CONTROL_STATE_VALUE_OFF: NSInteger = 0;
/// `NSEventModifierFlags` bits (`NSEvent.h`) — confirmed against
/// `objc2-app-kit`'s generated `NSEvent.rs` (pulled transitively via
/// `winit` on macOS), not recalled from memory.
const NS_EVENT_MODIFIER_FLAG_SHIFT: NSUInteger = 1 << 17;
const NS_EVENT_MODIFIER_FLAG_CONTROL: NSUInteger = 1 << 18;
const NS_EVENT_MODIFIER_FLAG_OPTION: NSUInteger = 1 << 19;
const NS_EVENT_MODIFIER_FLAG_COMMAND: NSUInteger = 1 << 20;
/// `NSVariableStatusItemLength` (`NSStatusBar.h`) — let the status item
/// size itself to its content instead of a fixed width.
const NS_VARIABLE_STATUS_ITEM_LENGTH: CGFloat = -1.0;

extern "C" {
    fn objc_getClass(name: *const c_char) -> Id;
    fn sel_registerName(name: *const c_char) -> Sel;
    /// Declared with zero parameters deliberately: it is never *called*
    /// through this declaration directly (that would be the banned
    /// variadic-call path). Every real call transmutes its address to
    /// the exact `extern "C" fn(Id, Sel, ..) -> R` the call site needs —
    /// see [`send0`]/[`send1`]/[`send3`]/[`send7`].
    fn objc_msgSend();

    fn objc_getProtocol(name: *const c_char) -> Id;
    fn objc_allocateClassPair(superclass: Id, name: *const c_char, extra_bytes: usize) -> Id;
    fn objc_registerClassPair(class: Id);
    fn class_addProtocol(class: Id, protocol: Id) -> ObjcBool;
    fn class_addMethod(
        class: Id,
        selector: Sel,
        imp: *const c_void,
        type_encoding: *const c_char,
    ) -> ObjcBool;

    fn objc_autoreleasePoolPush() -> *mut c_void;
    fn objc_autoreleasePoolPop(pool: *mut c_void);
}

#[link(name = "AppKit", kind = "framework")]
extern "C" {}

// ---------------------------------------------------------------------
// Low-level send helpers — see `objc_msgSend`'s own doc above.
// ---------------------------------------------------------------------

unsafe fn send0<R>(receiver: Id, selector: Sel) -> R {
    let imp = std::mem::transmute::<*const (), unsafe extern "C" fn(Id, Sel) -> R>(
        objc_msgSend as *const (),
    );
    imp(receiver, selector)
}

unsafe fn send1<A1, R>(receiver: Id, selector: Sel, a1: A1) -> R {
    let imp = std::mem::transmute::<*const (), unsafe extern "C" fn(Id, Sel, A1) -> R>(
        objc_msgSend as *const (),
    );
    imp(receiver, selector, a1)
}

unsafe fn send3<A1, A2, A3, R>(receiver: Id, selector: Sel, a1: A1, a2: A2, a3: A3) -> R {
    let imp = std::mem::transmute::<*const (), unsafe extern "C" fn(Id, Sel, A1, A2, A3) -> R>(
        objc_msgSend as *const (),
    );
    imp(receiver, selector, a1, a2, a3)
}

/// #558 vibrancy review round 12: [`NSLayoutConstraint`]'s own pre-anchor
/// class-method constructor (`constraintWithItem:attribute:relatedBy:
/// toItem:attribute:multiplier:constant:`, macOS 10.7+) needs seven
/// arguments — see [`pin_edges_to_target`]'s own doc for why that
/// constructor, not the newer `NSLayoutAnchor` convenience API this
/// module used before, is what it calls.
#[allow(clippy::too_many_arguments)]
unsafe fn send7<A1, A2, A3, A4, A5, A6, A7, R>(
    receiver: Id,
    selector: Sel,
    a1: A1,
    a2: A2,
    a3: A3,
    a4: A4,
    a5: A5,
    a6: A6,
    a7: A7,
) -> R {
    let imp = std::mem::transmute::<
        *const (),
        unsafe extern "C" fn(Id, Sel, A1, A2, A3, A4, A5, A6, A7) -> R,
    >(objc_msgSend as *const ());
    imp(receiver, selector, a1, a2, a3, a4, a5, a6, a7)
}

fn sel(name: &str) -> Sel {
    let cname = CString::new(name).expect("mikui-native: selector name must not contain NUL");
    unsafe { sel_registerName(cname.as_ptr()) }
}

fn class(name: &str) -> Id {
    let cname = CString::new(name).expect("mikui-native: class name must not contain NUL");
    let cls = unsafe { objc_getClass(cname.as_ptr()) };
    assert!(
        !cls.is_null(),
        "mikui-native: AppKit class {name:?} not found — is the AppKit framework linked \
         and this process actually running on macOS?"
    );
    cls
}

/// `NSApplication.sharedApplication` — lazily creates the process's
/// shared application singleton if it doesn't already exist, so this is
/// safe to call before any other AppKit setup has run. Not owned by the
/// caller (accessor method, not `alloc`/`new`/`copy`): never released.
fn shared_application() -> Id {
    unsafe { send0(class("NSApplication"), sel("sharedApplication")) }
}

/// `[NSThread isMainThread]`. AppKit's own documented requirement —
/// `NSApplication`/`NSMenu`/`NSStatusBar` are simply not safe to drive
/// off the main thread, and the failure mode off it ranges from a
/// silent no-op to a crash deep inside AppKit, not a clean Rust-level
/// error this crate could catch and return instead.
fn assert_main_thread() {
    let is_main: ObjcBool = unsafe { send0(class("NSThread"), sel("isMainThread")) };
    assert!(
        from_objc_bool(is_main),
        "mikui-native: must be called from the main thread — AppKit's \
         NSApplication/NSMenu/NSStatusBar are not safe to drive from any other thread"
    );
}

struct AutoreleasePool(*mut c_void);

impl AutoreleasePool {
    fn new() -> Self {
        Self(unsafe { objc_autoreleasePoolPush() })
    }
}

impl Drop for AutoreleasePool {
    fn drop(&mut self) {
        unsafe { objc_autoreleasePoolPop(self.0) };
    }
}

/// Builds an autoreleased `NSString` via `initWithBytes:length:encoding:`
/// rather than going through a `CString`/`stringWithUTF8String:` pair —
/// avoids both the `CString::new` panic on an embedded NUL byte and any
/// implicit assumption that a menu title never contains one.
fn ns_string(value: &str) -> Id {
    let obj: Id = unsafe { send0(class("NSString"), sel("alloc")) };
    let bytes = value.as_bytes();
    let initialized: Id = unsafe {
        send3(
            obj,
            sel("initWithBytes:length:encoding:"),
            bytes.as_ptr() as *const c_void,
            bytes.len() as NSUInteger,
            NS_UTF8_STRING_ENCODING,
        )
    };
    // Autorelease so every call site below can treat this exactly like
    // the many AppKit convenience constructors it's substituting for,
    // without a matching `release` of its own to remember.
    unsafe { send0::<Id>(initialized, sel("autorelease")) }
}

/// Reads an `NSString`'s UTF-8 bytes back into an owned Rust `String`,
/// copying immediately (test/introspection use only — see the
/// `__debug_*` functions below) rather than holding onto the `char *`
/// `UTF8String` hands back, which is only valid for the `NSString`
/// object's own lifetime.
fn string_from_ns_string(value: Id) -> String {
    if value.is_null() {
        return String::new();
    }
    let ptr: *const c_char = unsafe { send0(value, sel("UTF8String")) };
    if ptr.is_null() {
        return String::new();
    }
    unsafe { CStr::from_ptr(ptr) }
        .to_string_lossy()
        .into_owned()
}

fn board_text(board: Id) -> Option<String> {
    unsafe {
        let text: Id = send1(board, sel("stringForType:"), ns_string(PASTEBOARD_TEXT));
        (!text.is_null()).then(|| string_from_ns_string(text))
    }
}

fn set_board_text(board: Id, text: &str) -> bool {
    unsafe {
        send0::<isize>(board, sel("clearContents"));
        let set: unsafe extern "C" fn(Id, Sel, Id, Id) -> ObjcBool =
            std::mem::transmute(objc_msgSend as *const ());
        from_objc_bool(set(
            board,
            sel("setString:forType:"),
            ns_string(text),
            ns_string(PASTEBOARD_TEXT),
        ))
    }
}

fn general_board() -> Id {
    unsafe { send0(class("NSPasteboard"), sel("generalPasteboard")) }
}

/// The general pasteboard's plain text, if it holds any.
pub fn pasteboard_text() -> Option<String> {
    let _pool = AutoreleasePool::new();
    board_text(general_board())
}

/// Replace the general pasteboard's contents with plain `text`.
pub fn set_pasteboard_text(text: &str) -> bool {
    let _pool = AutoreleasePool::new();
    set_board_text(general_board(), text)
}

/// Write then read `text` through a private, uniquely named pasteboard, so a
/// test never touches what the user copied.
#[doc(hidden)]
pub fn __debug_private_pasteboard_round_trip(text: &str) -> Option<String> {
    let _pool = AutoreleasePool::new();
    unsafe {
        let board: Id = send0(class("NSPasteboard"), sel("pasteboardWithUniqueName"));
        if !set_board_text(board, text) {
            return None;
        }
        let read = board_text(board);
        send0::<isize>(board, sel("releaseGlobally"));
        read
    }
}

/// The pointer shapes the retained shell asks for.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum AppKitCursor {
    Arrow,
    PointingHand,
    IBeam,
}

/// Make `cursor` the current pointer shape. Call on the main thread.
pub fn set_cursor(cursor: AppKitCursor) {
    let _pool = AutoreleasePool::new();
    let name = match cursor {
        AppKitCursor::Arrow => "arrowCursor",
        AppKitCursor::PointingHand => "pointingHandCursor",
        AppKitCursor::IBeam => "IBeamCursor",
    };
    unsafe {
        let shape: Id = send0(class("NSCursor"), sel(name));
        send0::<()>(shape, sel("set"));
    }
}

// NSPasteboardTypeString's value.
const PASTEBOARD_TEXT: &str = "public.utf8-plain-text";

fn modifier_mask(modifiers: Modifiers) -> NSUInteger {
    let mut mask = 0;
    if modifiers.shift {
        mask |= NS_EVENT_MODIFIER_FLAG_SHIFT;
    }
    if modifiers.control {
        mask |= NS_EVENT_MODIFIER_FLAG_CONTROL;
    }
    if modifiers.option {
        mask |= NS_EVENT_MODIFIER_FLAG_OPTION;
    }
    if modifiers.command {
        mask |= NS_EVENT_MODIFIER_FLAG_COMMAND;
    }
    mask
}

// ---------------------------------------------------------------------
// Action routing: one hand-registered runtime class, one process-
// lifetime instance, shared as every menu's `delegate` and every
// actionable item's `target` — see issue #555's own "Implementation
// notes" for why a shared delegate rather than a per-item callback.
// `NSMenuDelegate` itself has no click-delivery method (every one of its
// methods is `@optional` and none of them fire on an item click) — clicks
// go to the clicked item's own `target`/`action` pair instead, which is
// exactly what the shared instance's `handleMenuAction:` method below
// receives.
// ---------------------------------------------------------------------

static ACTIONS: Mutex<Option<VecDeque<MenuItemId>>> = Mutex::new(None);

fn push_action(id: MenuItemId) {
    let mut queue = ACTIONS.lock().expect("mikui-native: action queue poisoned");
    queue.get_or_insert_with(VecDeque::new).push_back(id);
}

pub(crate) fn poll_actions() -> Vec<MenuItemId> {
    let mut queue = ACTIONS.lock().expect("mikui-native: action queue poisoned");
    queue.get_or_insert_with(VecDeque::new).drain(..).collect()
}

/// `v@:@` — void return, taking the implicit `self`/`_cmd` plus one
/// object argument (the clicked `NSMenuItem`, AppKit's own convention
/// for a plain `(id)sender` action method).
extern "C" fn handle_menu_action(_this: Id, _cmd: Sel, sender: Id) {
    // AppKit calls into this directly from its own event-dispatch stack;
    // an unwinding panic crossing that boundary is undefined behavior,
    // not a Rust panic some outer `catch_unwind` would ever see.
    let outcome = std::panic::catch_unwind(|| {
        let tag: NSInteger = unsafe { send0(sender, sel("tag")) };
        push_action(tag as MenuItemId);
    });
    if outcome.is_err() {
        eprintln!("mikui-native: panic in menu action handler, suppressed at the FFI boundary");
    }
}

/// The responder chain's selector for the id of a standard command.
fn standard_action(id: MenuItemId) -> Option<&'static str> {
    match id {
        MenuItem::COPY => Some("copy:"),
        MenuItem::SELECT_ALL => Some("selectAll:"),
        _ => None,
    }
}

/// `validateMenuItem:` of the shared target, asked only in a menu that
/// validates its items.
extern "C" fn validate_menu_item(_this: Id, _cmd: Sel, item: Id) -> ObjcBool {
    let disabled: Id = unsafe { send0(item, sel("representedObject")) };
    to_objc_bool(disabled.is_null())
}

fn shared_target() -> Id {
    static SHARED_TARGET: OnceLock<SharedTarget> = OnceLock::new();

    /// `Id` is a raw pointer, so it isn't `Sync` by default — this
    /// process-lifetime singleton (deliberately never released, see its
    /// own construction site) is only ever read, and AppKit itself
    /// requires every real use of it to already be on the main thread
    /// (`assert_main_thread`), so sharing the pointer value across
    /// threads here is sound even though nothing is ever mutated through
    /// it from Rust.
    struct SharedTarget(Id);
    unsafe impl Send for SharedTarget {}
    unsafe impl Sync for SharedTarget {}

    SHARED_TARGET
        .get_or_init(|| {
            // `OnceLock::get_or_init` already guarantees this closure
            // runs at most once across however many threads race to
            // call `shared_target`, so registering the runtime class
            // here needs no `Once` of its own.
            register_target_class();
            let target_class = class("MikuiNativeMenuTarget");
            let instance: Id = unsafe { send0(target_class, sel("alloc")) };
            let instance: Id = unsafe { send0(instance, sel("init")) };
            // Intentionally retained forever: this is the single shared
            // `target`/`delegate` every installed menu and item points
            // at for the life of the process. `target`/`delegate` are
            // both weak references in AppKit — releasing this instance
            // while any menu still existed would leave those as dangling
            // pointers, crashing on the next click.
            SharedTarget(instance)
        })
        .0
}

fn register_target_class() {
    let name = CString::new("MikuiNativeMenuTarget").unwrap();
    let existing = unsafe { objc_getClass(name.as_ptr()) };
    if !existing.is_null() {
        // Already registered (e.g. a previous call in this same process
        // — `Once` already prevents that from this crate's own call
        // sites, but `objc_allocateClassPair` returns nil for a name
        // that's registered at all, including by something else
        // entirely, so re-checking here is the only way to fail loudly
        // instead of hitting that nil below).
        return;
    }

    let superclass = class("NSObject");
    let new_class = unsafe { objc_allocateClassPair(superclass, name.as_ptr(), 0) };
    assert!(
        !new_class.is_null(),
        "mikui-native: objc_allocateClassPair(\"MikuiNativeMenuTarget\") returned nil"
    );

    let action_selector = sel("handleMenuAction:");
    let type_encoding = CString::new("v@:@").unwrap();
    let added = unsafe {
        class_addMethod(
            new_class,
            action_selector,
            handle_menu_action as *const c_void,
            type_encoding.as_ptr(),
        )
    };
    assert!(
        from_objc_bool(added),
        "mikui-native: class_addMethod(handleMenuAction:) failed"
    );

    #[cfg(target_arch = "aarch64")]
    let validation = c"B@:@";
    #[cfg(target_arch = "x86_64")]
    let validation = c"c@:@";
    let added = unsafe {
        class_addMethod(
            new_class,
            sel("validateMenuItem:"),
            validate_menu_item as *const c_void,
            validation.as_ptr(),
        )
    };
    assert!(
        from_objc_bool(added),
        "mikui-native: class_addMethod(validateMenuItem:) failed"
    );

    // Best-effort `NSMenuDelegate` conformance: every one of its methods
    // is `@optional` and this class implements none of them (action
    // routing goes through `target`/`action`, not the delegate — see
    // this module's own doc above), so conformance itself has no
    // behavioral effect. Added anyway, since it costs nothing and
    // documents the shared-delegate relationship to anything that
    // inspects the class at runtime.
    let protocol_name = CString::new("NSMenuDelegate").unwrap();
    let protocol = unsafe { objc_getProtocol(protocol_name.as_ptr()) };
    if !protocol.is_null() {
        unsafe {
            class_addProtocol(new_class, protocol);
        }
    }

    unsafe { objc_registerClassPair(new_class) };
}

// ---------------------------------------------------------------------
// Menu bar construction
// ---------------------------------------------------------------------

/// Builds a real, retained (`+1`, owned by this call) `NSMenu` from a
/// model [`Menu`], recursively building and wiring any nested submenus —
/// see issue #555's own "Implementation notes" for the
/// build-submenu-items-first-then-wrap convention this follows. The
/// returned menu's single owned reference is the caller's to balance
/// (typically by handing it to `setSubmenu:`/`setMainMenu:`, which each
/// retain their own, then releasing this one).
fn build_menu(menu: &Menu, target: Id) -> Id {
    let title = ns_string(&menu.title);
    let ns_menu: Id = unsafe { send0(class("NSMenu"), sel("alloc")) };
    let ns_menu: Id = unsafe { send1(ns_menu, sel("initWithTitle:"), title) };

    // Without this, AppKit auto-manages `enabled` from target/action
    // validation instead of honoring `MenuItem::enabled` directly. A menu with
    // a standard command needs that validation; its other items answer it with
    // their `enabled`.
    let validated = menu
        .entries
        .iter()
        .any(|entry| matches!(entry, MenuEntry::Item(item) if standard_action(item.id).is_some()));
    unsafe {
        send1::<ObjcBool, ()>(
            ns_menu,
            sel("setAutoenablesItems:"),
            to_objc_bool(validated),
        );
    }
    unsafe {
        send1::<Id, ()>(ns_menu, sel("setDelegate:"), target);
    }

    for entry in &menu.entries {
        match entry {
            MenuEntry::Item(item) => {
                let ns_item = build_menu_item(item, target);
                unsafe {
                    send1::<Id, ()>(ns_menu, sel("addItem:"), ns_item);
                    send0::<()>(ns_item, sel("release"));
                }
            }
            MenuEntry::Separator => {
                let separator: Id = unsafe { send0(class("NSMenuItem"), sel("separatorItem")) };
                unsafe {
                    send1::<Id, ()>(ns_menu, sel("addItem:"), separator);
                }
            }
            MenuEntry::Submenu(submenu) => {
                let ns_submenu = build_menu(submenu, target);
                let wrapper_title = ns_string(&submenu.title);
                let wrapper: Id = unsafe { send0(class("NSMenuItem"), sel("alloc")) };
                let wrapper: Id = unsafe {
                    send3(
                        wrapper,
                        sel("initWithTitle:action:keyEquivalent:"),
                        wrapper_title,
                        std::ptr::null::<c_void>(),
                        ns_string(""),
                    )
                };
                unsafe {
                    send1::<Id, ()>(wrapper, sel("setSubmenu:"), ns_submenu);
                }
                unsafe {
                    send0::<()>(ns_submenu, sel("release"));
                    send1::<Id, ()>(ns_menu, sel("addItem:"), wrapper);
                    send0::<()>(wrapper, sel("release"));
                }
            }
        }
    }

    ns_menu
}

/// Builds a real, retained (`+1`, owned by this call — the caller
/// releases it after `addItem:`) `NSMenuItem` for one actionable
/// [`MenuItem`].
fn build_menu_item(item: &MenuItem, target: Id) -> Id {
    let title = ns_string(&item.title);
    let (key_text, modifiers) = match &item.key_equivalent {
        Some(ke) => (ke.key.to_string(), ke.modifiers),
        // AppKit's own "no shortcut" value is an empty string, not a
        // placeholder character — a stray NUL char here would otherwise
        // become a literal (if invisible) one-character key equivalent.
        None => (String::new(), Modifiers::default()),
    };
    let key_string = ns_string(&key_text);

    // A standard command goes to the responder chain: no target. A disabled
    // one has no action either, so that validation cannot enable it.
    let standard = standard_action(item.id);
    let action = match standard {
        Some(name) if item.enabled => sel(name),
        Some(_) => std::ptr::null(),
        None => sel("handleMenuAction:"),
    };
    let ns_item: Id = unsafe { send0(class("NSMenuItem"), sel("alloc")) };
    let ns_item: Id = unsafe {
        send3(
            ns_item,
            sel("initWithTitle:action:keyEquivalent:"),
            title,
            action,
            key_string,
        )
    };

    unsafe {
        if standard.is_none() {
            send1::<Id, ()>(ns_item, sel("setTarget:"), target);
            if !item.enabled {
                // What `validateMenuItem:` reads.
                send1::<Id, ()>(ns_item, sel("setRepresentedObject:"), ns_string("disabled"));
            }
        }
        send1::<NSInteger, ()>(ns_item, sel("setTag:"), item.id as NSInteger);
        send1::<ObjcBool, ()>(ns_item, sel("setEnabled:"), to_objc_bool(item.enabled));
        send1::<NSInteger, ()>(
            ns_item,
            sel("setState:"),
            if item.checked {
                NS_CONTROL_STATE_VALUE_ON
            } else {
                NS_CONTROL_STATE_VALUE_OFF
            },
        );
        if item.key_equivalent.is_some() {
            send1::<NSUInteger, ()>(
                ns_item,
                sel("setKeyEquivalentModifierMask:"),
                modifier_mask(modifiers),
            );
        }
    }

    ns_item
}

pub(crate) fn install_menu_bar(menu_bar: &MenuBar) {
    assert_main_thread();
    let _pool = AutoreleasePool::new();
    let target = shared_target();

    let app = shared_application();
    let menu_bar_model = Menu {
        title: String::new(),
        entries: menu_bar
            .menus
            .iter()
            .cloned()
            .map(MenuEntry::Submenu)
            .collect(),
    };
    let ns_menu_bar = build_menu(&menu_bar_model, target);
    unsafe {
        send1::<Id, ()>(app, sel("setMainMenu:"), ns_menu_bar);
        send0::<()>(ns_menu_bar, sel("release"));
    }

    // #555 implementation notes: `NSApplication.setWindowsMenu:` is the
    // one extra, easy-to-miss step macOS needs to auto-populate the
    // standard "Window" menu's open-window list — but only for a
    // genuine *top-level* menu titled exactly "Window"
    // ([`MenuBar::windows_menu`]'s own exact-title match), never a
    // same-titled submenu nested anywhere else in the tree (a tray
    // menu, a submenu-of-a-submenu, …). Deliberately done here against
    // the already-installed `mainMenu`, by top-level index, rather than
    // inside `build_menu` — that recursive helper is shared by every
    // submenu at every depth (and by `install_status_item`'s own tray
    // menu), so a check living there has no way to tell "this is a
    // real top-level menu" from "this is some nested submenu that
    // happens to share the title".
    //
    // And when the *new* menu bar has no top-level "Window" menu at
    // all, any previous registration's items must be cleared —
    // `setMainMenu:` only swaps out `mainMenu` itself, it has no idea
    // `windowsMenu` was ever pointed at part of the menu it just
    // replaced, so without the `else` below a caller that installs
    // `[App, Window]` and later replaces it with `[App, Tools]` would
    // leave AppKit's Window menu, and its still-live, now-orphaned
    // items, stuck reachable through the old reference.
    if let Some(index) = menu_bar
        .menus
        .iter()
        .position(|menu| menu.title == "Window")
    {
        let main_menu: Id = unsafe { send0(app, sel("mainMenu")) };
        let item: Id = unsafe { send1(main_menu, sel("itemAtIndex:"), index as NSInteger) };
        let submenu: Id = unsafe { send0(item, sel("submenu")) };
        unsafe {
            send1::<Id, ()>(app, sel("setWindowsMenu:"), submenu);
        }
    } else {
        // Empirically verified against real AppKit, not just inferred
        // from docs: `-setWindowsMenu:` is a one-shot setter —
        // `-setWindowsMenu:nil`, and in fact any further
        // `-setWindowsMenu:` call at all, is silently ignored once
        // `windowsMenu` already holds a real menu, no matter what's
        // passed. So instead of fighting that, empty the *old* menu's
        // own item list directly: `windowsMenu` keeps pointing at the
        // same (now harmless, item-less) `NSMenu` instance, but
        // nothing from the previous "Window" menu — the actual risk
        // this guards against — stays reachable through it.
        let old_windows_menu: Id = unsafe { send0(app, sel("windowsMenu")) };
        if !old_windows_menu.is_null() {
            unsafe {
                send0::<()>(old_windows_menu, sel("removeAllItems"));
            }
        }
    }
}

// ---------------------------------------------------------------------
// Status item (tray icon)
// ---------------------------------------------------------------------

pub(crate) struct StatusItemHandleImpl {
    /// Our own explicit extra retain on top of `statusItemWithLength:`'s
    /// autoreleased return — see [`install_status_item`]'s own doc for
    /// why that extra retain is required at all.
    item: Id,
}

impl Drop for StatusItemHandleImpl {
    fn drop(&mut self) {
        let _pool = AutoreleasePool::new();
        let status_bar: Id = unsafe { send0(class("NSStatusBar"), sel("systemStatusBar")) };
        unsafe {
            send1::<Id, ()>(status_bar, sel("removeStatusItem:"), self.item);
            send0::<()>(self.item, sel("release"));
        }
    }
}

pub(crate) fn install_status_item(config: &StatusItem) -> StatusItemHandleImpl {
    assert_main_thread();
    let _pool = AutoreleasePool::new();
    let target = shared_target();

    // `NSStatusBar.systemStatusBar` needs the process's window-server
    // connection already established, which only happens as a side
    // effect of `NSApplication.sharedApplication` — calling it here
    // (not just relying on `install_menu_bar` to have run first) is
    // what keeps a status-item-only caller (no menu bar at all) from
    // crashing deep inside CoreGraphics the first time it touches the
    // status bar.
    let _app = shared_application();

    let status_bar: Id = unsafe { send0(class("NSStatusBar"), sel("systemStatusBar")) };
    let item: Id = unsafe {
        send1(
            status_bar,
            sel("statusItemWithLength:"),
            NS_VARIABLE_STATUS_ITEM_LENGTH,
        )
    };
    // `statusItemWithLength:` is an accessor-style method (no
    // alloc/new/copy prefix), so its return is autoreleased, not owned —
    // without this explicit retain it can vanish the moment the current
    // autorelease pool drains, before `StatusItemHandleImpl` ever gets a
    // chance to use it.
    unsafe {
        send0::<()>(item, sel("retain"));
    }

    if let Some(title) = &config.title {
        let button: Id = unsafe { send0(item, sel("button")) };
        if !button.is_null() {
            let ns_title = ns_string(title);
            unsafe {
                send1::<Id, ()>(button, sel("setTitle:"), ns_title);
            }
        }
    }

    if let Some(menu) = &config.menu {
        let ns_menu = build_menu(menu, target);
        unsafe {
            send1::<Id, ()>(item, sel("setMenu:"), ns_menu);
            send0::<()>(ns_menu, sel("release"));
        }
    }

    StatusItemHandleImpl { item }
}

// ---------------------------------------------------------------------
// Test-only introspection seam. `#[doc(hidden)]` and not part of this
// crate's real public contract — `tests/macos_appkit.rs` (an external,
// `harness = false` integration test, since AppKit requires the real
// process main thread and libtest does not run tests there) needs a way
// to read back the real `NSMenu`/`NSStatusItem` state
// `install_menu_bar`/`install_status_item`'s minimal public API
// deliberately exposes nothing about.
// ---------------------------------------------------------------------

#[doc(hidden)]
pub fn __debug_top_level_menu_titles() -> Vec<String> {
    assert_main_thread();
    let app = shared_application();
    let main_menu: Id = unsafe { send0(app, sel("mainMenu")) };
    if main_menu.is_null() {
        return Vec::new();
    }
    let count: NSInteger = unsafe { send0(main_menu, sel("numberOfItems")) };
    (0..count)
        .map(|index| {
            let item: Id = unsafe { send1(main_menu, sel("itemAtIndex:"), index) };
            let title: Id = unsafe { send0(item, sel("title")) };
            string_from_ns_string(title)
        })
        .collect()
}

#[doc(hidden)]
pub fn __debug_top_level_menu_delegate_is_shared_target(top_index: isize) -> bool {
    assert_main_thread();
    let app = shared_application();
    let main_menu: Id = unsafe { send0(app, sel("mainMenu")) };
    let item: Id = unsafe { send1(main_menu, sel("itemAtIndex:"), top_index as NSInteger) };
    let submenu: Id = unsafe { send0(item, sel("submenu")) };
    let delegate: Id = unsafe { send0(submenu, sel("delegate")) };
    delegate == shared_target()
}

#[doc(hidden)]
pub fn __debug_windows_menu_is_top_level_submenu(top_index: isize) -> bool {
    assert_main_thread();
    let app = shared_application();
    let main_menu: Id = unsafe { send0(app, sel("mainMenu")) };
    let item: Id = unsafe { send1(main_menu, sel("itemAtIndex:"), top_index as NSInteger) };
    let submenu: Id = unsafe { send0(item, sel("submenu")) };
    let windows_menu: Id = unsafe { send0(app, sel("windowsMenu")) };
    !submenu.is_null() && submenu == windows_menu
}

#[doc(hidden)]
pub fn __debug_windows_menu_is_none() -> bool {
    assert_main_thread();
    let app = shared_application();
    let windows_menu: Id = unsafe { send0(app, sel("windowsMenu")) };
    windows_menu.is_null()
}

/// `0` whether `windowsMenu` is literally null (never set — see
/// [`__debug_windows_menu_is_none`]) or a real, but item-less, `NSMenu`
/// (the only way `install_menu_bar` can detach a *previous*
/// registration's items — see its own doc for why `setWindowsMenu:nil`
/// doesn't do that once `windowsMenu` already holds a real menu).
#[doc(hidden)]
pub fn __debug_windows_menu_item_count() -> isize {
    assert_main_thread();
    let app = shared_application();
    let windows_menu: Id = unsafe { send0(app, sel("windowsMenu")) };
    if windows_menu.is_null() {
        return 0;
    }
    let count: NSInteger = unsafe { send0(windows_menu, sel("numberOfItems")) };
    count as isize
}

#[doc(hidden)]
pub fn __debug_trigger_top_level_submenu_item(top_index: isize, item_index: isize) {
    assert_main_thread();
    let app = shared_application();
    let main_menu: Id = unsafe { send0(app, sel("mainMenu")) };
    let item: Id = unsafe { send1(main_menu, sel("itemAtIndex:"), top_index as NSInteger) };
    let submenu: Id = unsafe { send0(item, sel("submenu")) };
    unsafe {
        send1::<NSInteger, ()>(
            submenu,
            sel("performActionForItemAtIndex:"),
            item_index as NSInteger,
        );
    }
}

#[doc(hidden)]
pub fn __debug_status_item_title(handle: &crate::StatusItemHandle) -> Option<String> {
    assert_main_thread();
    let item = handle.0.item;
    let button: Id = unsafe { send0(item, sel("button")) };
    if button.is_null() {
        return None;
    }
    let title: Id = unsafe { send0(button, sel("title")) };
    let title = string_from_ns_string(title);
    if title.is_empty() {
        None
    } else {
        Some(title)
    }
}

#[doc(hidden)]
pub fn __debug_status_item_menu_item_count(handle: &crate::StatusItemHandle) -> isize {
    assert_main_thread();
    let item = handle.0.item;
    let menu: Id = unsafe { send0(item, sel("menu")) };
    if menu.is_null() {
        return 0;
    }
    let count: NSInteger = unsafe { send0(menu, sel("numberOfItems")) };
    count as isize
}

#[doc(hidden)]
pub fn __debug_trigger_status_item_menu(handle: &crate::StatusItemHandle, item_index: isize) {
    assert_main_thread();
    let item = handle.0.item;
    let menu: Id = unsafe { send0(item, sel("menu")) };
    unsafe {
        send1::<NSInteger, ()>(
            menu,
            sel("performActionForItemAtIndex:"),
            item_index as NSInteger,
        );
    }
}

// ---------------------------------------------------------------------
// Window vibrancy (#558): a real `NSVisualEffectView` installed
// *behind* a caller-supplied `NSView`, as a new sibling in that view's
// own superview — never as a replacement for anything. Unlike the menu
// bar/status item above, this crate builds no `NSWindow` of its own
// here — the window already exists (a host's winit window, typically)
// by the time [`install_vibrancy`] is called, so this operates on a
// caller-supplied raw `NSView*` rather than anything constructed in
// this module.
//
// Correctness reference, with one deliberate deviation: informed by
// reading the `window-vibrancy` crate's own macOS source (not depended
// on — see this crate's own "zero external dependencies" doc at the
// top of `lib.rs`) for the general shape of the recipe, but NOT its
// exact mechanism. That crate's own recipe is `[window setContentView:
// blurredView]` then `[blurredView addSubview: originalContentView]` —
// i.e. it *replaces* `window.contentView` with the vibrancy view and
// reparents the original content view underneath it. That is unsafe
// for a winit-owned window specifically — verified by reading `winit`
// 0.30.13's own vendored source
// (`platform_impl::macos::window_delegate::WindowDelegate::view`,
// `window_delegate.rs:806`): `unsafe { Retained::cast(self.window()
// .contentView().unwrap()) }`, documented there with "SAFETY: The view
// inside WinitWindow is always `WinitView`" — an assumption this crate
// would silently break if it ever replaced `contentView`. That `view()`
// accessor backs, among others: `windowDidResignKey:`'s own focus-loss
// handling (`window_delegate.rs:225`, `self.view().reset_modifiers()`);
// `set_ime_cursor_area`/`set_ime_allowed` (`window_delegate.rs:1561`,
// `:1566`); and the `raw_window_handle` `ns_view` pointer itself
// (`window_delegate.rs:1632`/`:1641`/`:1655`,
// `Retained::as_ptr(&self.view())`). Once `contentView` became the
// `NSVisualEffectView` instead, every one of those would treat an
// `NSVisualEffectView*` as a `WinitView*` and read ivars/call methods
// that don't exist on it — memory corruption, not a clean failure —
// and any `raw_window_handle` obtained afterward would point at the
// vibrancy view rather than the real content view. So this module
// instead inserts
// the vibrancy view as a *sibling* of `ns_view`, in `ns_view`'s own
// `superview`, ordered behind it (`addSubview:positioned:relativeTo:`
// with `NSWindowBelow`) — `window.contentView` (whatever concrete type
// it is, `WinitView` included) is never read, written, or reparented
// by this module at all. AppKit draws a view's own subviews after
// (`addSubview:positioned:relativeTo:`'s ordering is only among
// siblings sharing one parent), so the still-untouched `ns_view`'s own
// rendering stays on top of the new vibrancy layer underneath it,
// exactly like the replacement recipe achieves — just without ever
// disturbing `ns_view`'s own identity or position in the tree.
//
// Forward-looking note (do not implement yet — #558's own scope note):
// the newer Liquid Glass material (macOS 26+) has real prior art in
// the Rio terminal's winit fork, which wraps a different AppKit type
// entirely for it — `NSGlassEffectView`, not `NSVisualEffectView`.
// That's separately-tracked, deferred work (the
// `SurfaceMaterial`/`PlatformHint` extensibility slot already reserved
// in `mikui-style`, #548); this module only ever builds the older,
// simpler `NSVisualEffectView` (macOS 10.10+).
// ---------------------------------------------------------------------

/// `NSWindowOrderingMode.NSWindowBelow` (`AppKit/NSApplication.h`) — used
/// with `addSubview:positioned:relativeTo:` to insert the vibrancy view
/// behind (not above) the view it's being installed alongside.
const NS_WINDOW_BELOW: NSInteger = -1;

/// `NSLayoutAttribute` raw values (`AppKit/NSLayoutConstraint.h`) needed
/// by [`pin_edges_to_target`]'s pre-anchor constraint constructor.
const NS_LAYOUT_ATTRIBUTE_TOP: NSInteger = 3;
const NS_LAYOUT_ATTRIBUTE_BOTTOM: NSInteger = 4;
const NS_LAYOUT_ATTRIBUTE_LEADING: NSInteger = 5;
const NS_LAYOUT_ATTRIBUTE_TRAILING: NSInteger = 6;
/// `NSLayoutRelation.NSLayoutRelationEqual` (`AppKit/NSLayoutConstraint.h`).
const NS_LAYOUT_RELATION_EQUAL: NSInteger = 0;

/// `NSRect` (`CGRect`'s AppKit alias): four `CGFloat`s.
#[repr(C)]
#[derive(Clone, Copy, Default, PartialEq)]
struct NSRect {
    x: CGFloat,
    y: CGFloat,
    width: CGFloat,
    height: CGFloat,
}

/// Sends a selector that returns an `NSRect` by value — e.g. `-frame`/
/// `-bounds` — through the correct ABI entry point for the current
/// architecture, rather than assuming plain `objc_msgSend` always
/// works for a struct return.
///
/// On arm64, a 4-`f64` struct is a Homogeneous Floating-point
/// Aggregate under AAPCS64 and passes/returns entirely in `V0`-`V3`, so
/// plain `objc_msgSend` (via [`send0`]) is correct — same reasoning
/// `crates/graphics/tests/macos_embedded_titlebar.rs` (#557) documents for
/// its own `NSRect` use, there deliberately scoped to arm64-only for
/// exactly this reason. On every other architecture (x86_64 macOS — no
/// macOS target mikui ships for today is one, but this module's own
/// production code, unlike that test file, is not `cfg`-gated off
/// non-arm64 builds, so it must still be correct there instead of
/// silently misbehaving), a 32-byte struct return instead goes through
/// the ABI's indirect-return convention: the caller passes a pointer to
/// pre-allocated storage as a hidden first argument, and the real
/// Objective-C runtime entry point for that shape is
/// `objc_msgSend_stret`, not `objc_msgSend`.
#[cfg(target_arch = "aarch64")]
unsafe fn send0_rect(receiver: Id, selector: Sel) -> NSRect {
    send0(receiver, selector)
}

#[cfg(not(target_arch = "aarch64"))]
unsafe fn send0_rect(receiver: Id, selector: Sel) -> NSRect {
    extern "C" {
        fn objc_msgSend_stret();
    }
    let imp = std::mem::transmute::<*const (), unsafe extern "C" fn(*mut NSRect, Id, Sel)>(
        objc_msgSend_stret as *const (),
    );
    let mut out = std::mem::MaybeUninit::<NSRect>::uninit();
    imp(out.as_mut_ptr(), receiver, selector);
    out.assume_init()
}

/// `NSVisualEffectView.Material` raw values (`AppKit/NSVisualEffectView.h`)
/// — confirmed against the `window-vibrancy` crate's own source (see
/// this section's own module doc), not recalled from memory alone.
fn material_raw_value(material: crate::VibrancyMaterial) -> NSInteger {
    use crate::VibrancyMaterial::*;
    match material {
        Titlebar => 3,
        Selection => 4,
        Menu => 5,
        Popover => 6,
        Sidebar => 7,
        HeaderView => 10,
        Sheet => 11,
        WindowBackground => 12,
        HudWindow => 13,
        FullScreenUi => 15,
        Tooltip => 17,
        ContentBackground => 18,
        UnderWindowBackground => 21,
        UnderPageBackground => 22,
    }
}

/// Each `VibrancyMaterial`'s own minimum macOS version — AppKit's real
/// SDK header (`AppKit.framework/.../NSVisualEffectView.h`)'s own
/// `API_AVAILABLE(macos(...))` annotations on each
/// `NSVisualEffectMaterial` enum case, not a guess — `material_raw_value`
/// alone says nothing about this, and passing `setMaterial:` a raw value
/// the running OS predates is an unsupported call AppKit's own docs
/// don't characterize any particular behavior for (#558 vibrancy review
/// round 12: this module's own doc advertises macOS 10.10+ for vibrancy
/// as a whole, but `UnderWindowBackground` — this crate's own
/// `#[default]` — needs 10.14, and every caller free to pick any
/// `VibrancyMaterial` variant could hit the same gap with
/// `Menu`/`Popover`/`Sidebar`, which the SDK header marks 10.11+, NOT
/// 10.10 — round 12 itself got this wrong for `Sidebar` specifically
/// (review round 13 caught it: the SDK header is unambiguous, only
/// `Titlebar`/`Selection` lack their own `API_AVAILABLE` annotation and
/// so inherit just the enum's blanket 10.10 one).
fn material_min_macos_version(material: crate::VibrancyMaterial) -> (NSInteger, NSInteger) {
    use crate::VibrancyMaterial::*;
    match material {
        Titlebar | Selection => (10, 10),
        Menu | Popover | Sidebar => (10, 11),
        HeaderView
        | Sheet
        | WindowBackground
        | HudWindow
        | FullScreenUi
        | Tooltip
        | ContentBackground
        | UnderWindowBackground
        | UnderPageBackground => (10, 14),
    }
}

/// `NSOperatingSystemVersion` (`Foundation/NSProcessInfo.h`) — a plain
/// three-`NSInteger` struct, used here only as an *argument* to
/// `isOperatingSystemAtLeastVersion:`, never a return value, so (per
/// [`send0_rect`]'s own doc on why struct *returns* need special
/// handling) plain [`send1`] marshals it correctly on every
/// architecture with no `objc_msgSend_stret` concern at all.
#[repr(C)]
#[derive(Clone, Copy)]
struct NSOperatingSystemVersion {
    major_version: NSInteger,
    minor_version: NSInteger,
    patch_version: NSInteger,
}

/// `[NSProcessInfo processInfo] isOperatingSystemAtLeastVersion:` — the
/// one real-AppKit call in this section, isolated into its own function
/// so [`select_available_material`] (the actual substitution decision)
/// stays pure and independently testable with an injected bool instead
/// of depending on whatever macOS version the test happens to run on.
fn os_at_least(major: NSInteger, minor: NSInteger) -> bool {
    let required = NSOperatingSystemVersion {
        major_version: major,
        minor_version: minor,
        patch_version: 0,
    };
    let process_info: Id = unsafe { send0(class("NSProcessInfo"), sel("processInfo")) };
    let supported: ObjcBool = unsafe {
        send1(
            process_info,
            sel("isOperatingSystemAtLeastVersion:"),
            required,
        )
    };
    from_objc_bool(supported)
}

/// Pure decision half of [`effective_material`] — substitutes
/// `VibrancyMaterial::Titlebar` (available since macOS 10.10, this
/// module's own declared floor for vibrancy as a whole — see
/// [`material_min_macos_version`]'s own doc for why `Sidebar`, round
/// 12's original fallback, does *not* qualify) whenever `supported` is
/// `false`, i.e. the running OS predates `material`'s own minimum
/// (#558 vibrancy review round 12, corrected in round 13). `Titlebar`
/// keeps a general-purpose translucent panel look rather than refusing
/// to install vibrancy at all on an older system. Split out from
/// [`os_at_least`]'s real AppKit call so this half can be unit-tested
/// directly with both `true` and `false`, regardless of which macOS
/// version actually runs the test.
fn select_available_material(
    material: crate::VibrancyMaterial,
    supported: bool,
) -> crate::VibrancyMaterial {
    if supported {
        material
    } else {
        crate::VibrancyMaterial::Titlebar
    }
}

/// Substitutes a material the running macOS predates with
/// `VibrancyMaterial::Titlebar` instead (#558 vibrancy review round 12,
/// corrected round 13) — see [`select_available_material`]'s own doc
/// for the policy and [`os_at_least`]'s for the real version check.
fn effective_material(material: crate::VibrancyMaterial) -> crate::VibrancyMaterial {
    let (min_major, min_minor) = material_min_macos_version(material);
    select_available_material(material, os_at_least(min_major, min_minor))
}

/// Test-only introspection seam (#558 vibrancy review round 14, Finding
/// 3): the real raw `NSVisualEffectMaterial` value `install_vibrancy`
/// would actually hand `setMaterial:` for `material`, on the OS version
/// the test is *actually running on* — i.e. `material_raw_value(
/// effective_material(material))`, the exact production pipeline, not a
/// copy of its fallback table a test could keep passing against even if
/// it drifted from the real one. Needed because the integration test's
/// previous hardcoded expectations (`Sidebar` always raw `7`,
/// `UnderWindowBackground` always raw `21`) silently assumed the
/// fallback never fires, which is false on any macOS older than each
/// material's own floor (round 12/13's whole point).
#[doc(hidden)]
pub fn __debug_effective_material_raw_value(material: crate::VibrancyMaterial) -> isize {
    material_raw_value(effective_material(material)) as isize
}

/// `NSVisualEffectView.State` raw values (`AppKit/NSVisualEffectView.h`).
fn state_raw_value(state: crate::VibrancyState) -> NSInteger {
    use crate::VibrancyState::*;
    match state {
        FollowsWindowActiveState => 0,
        Active => 1,
        Inactive => 2,
    }
}

/// Keeps the installed `NSVisualEffectView` alive and removable (#558
/// vibrancy review round 14, Finding 2). Before this, `install_vibrancy`
/// released its own `alloc`/`init` ownership right after `addSubview:`,
/// leaving the superview's `subviews` array as the view's *only* owner
/// and returning the caller no way to ever take it back out — removing
/// a sidebar (or any other view vibrancy was installed against) while
/// its window stayed open left an orphaned `NSVisualEffectView` behind,
/// and reinstalling vibrancy against a recreated sidebar stacked a
/// second one on top. Dropping this handle removes the view from its
/// superview and releases this struct's own retain — the view's
/// `pin_edges_to_target` constraints go with it (AppKit removes/
/// deactivates a view's constraints as part of `removeFromSuperview`).
#[derive(Debug)]
pub(crate) struct VibrancyHandleImpl {
    effect_view: Id,
}

impl Drop for VibrancyHandleImpl {
    fn drop(&mut self) {
        let _pool = AutoreleasePool::new();
        unsafe {
            send0::<()>(self.effect_view, sel("removeFromSuperview"));
            send0::<()>(self.effect_view, sel("release"));
        }
    }
}

/// Test-only introspection seam (#558 vibrancy review round 14, Finding
/// 2): the raw `NSVisualEffectView*` a [`crate::VibrancyHandle`] owns,
/// as an opaque integer identity a test can look for (by pointer
/// equality, not by guessing at AppKit's own object identity rules) in
/// a window's real subview list, before and after dropping the handle.
#[doc(hidden)]
pub fn __debug_vibrancy_handle_effect_view_ptr(handle: &crate::VibrancyHandle) -> usize {
    handle.0.effect_view as usize
}

/// Real implementation behind [`crate::install_vibrancy`] — see that
/// function's own doc for the full safety contract. `ns_view` is
/// trusted non-null and well-formed here; the public wrapper is what
/// carries the `unsafe` and the safety doc, since a bare `*mut c_void`
/// crossing the crate boundary is exactly the kind of input this
/// module can't itself verify.
pub(crate) fn install_vibrancy(
    ns_view: Id,
    material: crate::VibrancyMaterial,
    state: crate::VibrancyState,
) -> VibrancyHandleImpl {
    assert_main_thread();
    assert!(
        !ns_view.is_null(),
        "mikui-native: install_vibrancy requires a non-null NSView"
    );
    let _pool = AutoreleasePool::new();

    let window: Id = unsafe { send0(ns_view, sel("window")) };
    assert!(
        !window.is_null(),
        "mikui-native: install_vibrancy's NSView must already be installed in a real NSWindow"
    );
    let superview: Id = unsafe { send0(ns_view, sel("superview")) };
    assert!(
        !superview.is_null(),
        "mikui-native: install_vibrancy's NSView must have a superview to install the \
         vibrancy view alongside — a window-installed view always has one (the window's \
         own root/frame view)"
    );

    // Only this call's own initial frame, before Auto Layout's first
    // pass snaps `effect_view` to track `ns_view` exactly (see
    // `pin_edges_to_target`'s own doc) — avoids one visible frame at
    // `NSVisualEffectView`'s own zero-size default before that happens.
    let frame: NSRect = unsafe { send0_rect(ns_view, sel("frame")) };

    let effect_view: Id = unsafe { send0(class("NSVisualEffectView"), sel("alloc")) };
    let effect_view: Id = unsafe { send1(effect_view, sel("initWithFrame:"), frame) };
    unsafe {
        send1::<NSInteger, ()>(
            effect_view,
            sel("setMaterial:"),
            material_raw_value(effective_material(material)),
        );
        send1::<NSInteger, ()>(effect_view, sel("setState:"), state_raw_value(state));
        // `ns_view` itself is never read beyond this call's own frame
        // snapshot above and is never reparented, retained, or
        // released here — see this section's own module doc for why
        // that matters for a winit-owned view specifically.
        send3::<Id, NSInteger, Id, ()>(
            superview,
            sel("addSubview:positioned:relativeTo:"),
            effect_view,
            NS_WINDOW_BELOW,
            ns_view,
        );
        pin_edges_to_target(effect_view, ns_view);
    }
    // No `release()` here, unlike before round 14: `effect_view` keeps
    // its own `alloc`/`init` +1 ownership so `VibrancyHandleImpl::drop`
    // can remove and release it later — see that struct's own doc.
    VibrancyHandleImpl { effect_view }
}

/// Keep `effect_view`'s own frame exactly equal to `target`'s, on every
/// future resize, with no further Rust-side involvement needed (#558
/// vibrancy review round 11, Finding 3). The previous recipe instead gave
/// `effect_view` an `NSAutoresizingMaskOptions` of width+height both
/// flexible — which resizes *relative to the common superview*, not
/// relative to `target`. That's only equivalent to tracking `target`
/// when `target` itself always fills its superview; a `target` with its
/// own fixed-width autoresizing mask or Auto Layout constraints (e.g. a
/// fixed-width sidebar in a window that otherwise grows) would desync:
/// `effect_view` keeps stretching with the superview while `target`
/// stays put, so the blur drifts into whatever content sits next to
/// `target`.
///
/// Auto Layout constraints pinned directly to `target` have no such
/// assumption — AppKit's layout engine re-evaluates them against
/// `target`'s real, current frame on every layout pass, regardless of
/// *how* `target` itself got resized (its own autoresizing mask, its
/// own constraints, or an explicit `setFrame:`). `effect_view` must
/// first opt out of the legacy autoresizing-mask-to-constraints bridge
/// (`setTranslatesAutoresizingMaskIntoConstraints:NO`) — without that,
/// AppKit raises an auto-generated, conflicting set of constraints
/// alongside these explicit ones. `effect_view` and `target` are
/// guaranteed to share a common superview here (the caller just inserted
/// `effect_view` as `target`'s own sibling), which is all a same-level
/// constraint between them requires.
///
/// Built via `NSLayoutConstraint`'s pre-anchor class-method constructor
/// (`constraintWithItem:attribute:relatedBy:toItem:attribute:multiplier:
/// constant:`, macOS 10.7+), *not* the newer `NSLayoutAnchor`
/// convenience API (`view.leadingAnchor`, `constraintEqualToAnchor:`) —
/// #558 vibrancy review round 12: this module's own doc advertises
/// macOS 10.10+ for vibrancy as a whole, but `NSLayoutAnchor`'s own
/// anchor properties (`leadingAnchor`/`trailingAnchor`/`topAnchor`/
/// `bottomAnchor`) were only introduced in macOS 10.11 — sending one on
/// 10.10 is an unrecognized-selector exception, not a graceful
/// degradation. The class-method constructor used here predates even
/// this crate's own 10.10 floor, so it needs no version check at all
/// (unlike `effective_material`'s own OS check, which guards a genuinely
/// version-gated choice rather than always using the oldest-available
/// mechanism outright).
unsafe fn pin_edges_to_target(effect_view: Id, target: Id) {
    send1::<ObjcBool, ()>(
        effect_view,
        sel("setTranslatesAutoresizingMaskIntoConstraints:"),
        to_objc_bool(false),
    );
    let constraint_class = class("NSLayoutConstraint");
    for attribute in [
        NS_LAYOUT_ATTRIBUTE_LEADING,
        NS_LAYOUT_ATTRIBUTE_TRAILING,
        NS_LAYOUT_ATTRIBUTE_TOP,
        NS_LAYOUT_ATTRIBUTE_BOTTOM,
    ] {
        let constraint: Id = send7(
            constraint_class,
            sel("constraintWithItem:attribute:relatedBy:toItem:attribute:multiplier:constant:"),
            effect_view,
            attribute,
            NS_LAYOUT_RELATION_EQUAL,
            target,
            attribute,
            1.0_f64,
            0.0_f64,
        );
        send1::<ObjcBool, ()>(constraint, sel("setActive:"), to_objc_bool(true));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Modifiers;

    // Pure-Rust helpers only — anything touching AppKit needs the real
    // main thread and a running process, which `cargo test`'s libtest
    // harness does not provide (see `tests/macos_appkit.rs`).

    #[test]
    fn modifier_mask_combines_the_right_bits() {
        assert_eq!(modifier_mask(Modifiers::default()), 0);
        assert_eq!(
            modifier_mask(Modifiers::command().and(Modifiers::shift())),
            NS_EVENT_MODIFIER_FLAG_COMMAND | NS_EVENT_MODIFIER_FLAG_SHIFT
        );
        assert_eq!(
            modifier_mask(Modifiers::option().and(Modifiers::control())),
            NS_EVENT_MODIFIER_FLAG_OPTION | NS_EVENT_MODIFIER_FLAG_CONTROL
        );
    }

    #[test]
    fn objc_bool_round_trips() {
        assert!(from_objc_bool(to_objc_bool(true)));
        assert!(!from_objc_bool(to_objc_bool(false)));
    }

    #[test]
    fn vibrancy_material_raw_values_are_distinct() {
        use crate::VibrancyMaterial::*;
        let materials = [
            Titlebar,
            Selection,
            Menu,
            Popover,
            Sidebar,
            HeaderView,
            Sheet,
            WindowBackground,
            HudWindow,
            FullScreenUi,
            Tooltip,
            ContentBackground,
            UnderWindowBackground,
            UnderPageBackground,
        ];
        let mut raw_values: Vec<NSInteger> =
            materials.into_iter().map(material_raw_value).collect();
        raw_values.sort_unstable();
        raw_values.dedup();
        assert_eq!(
            raw_values.len(),
            materials.len(),
            "every VibrancyMaterial variant must map to a distinct raw NSInteger"
        );
    }

    // #558 vibrancy review round 14, Finding 3 self-review: the
    // integration tests (`crates/native/tests/macos_vibrancy.rs`,
    // `crates/graphics/tests/macos_vibrancy.rs`) now derive their own
    // expected raw value from `material_raw_value(effective_material(
    // ..))` — the exact pipeline under test — so neither can catch
    // `material_raw_value` itself mapping a variant to the wrong
    // `NSVisualEffectMaterial` raw value (the round-13-style tautology
    // the round-13 self-review already flagged for a different pair of
    // tests). Pins every variant directly against AppKit's own SDK
    // header literals (`NSVisualEffectView.h`'s `NSVisualEffectMaterial`
    // enum), independent of `effective_material`'s own fallback logic,
    // so the integration tests can legitimately limit themselves to
    // checking the real AppKit round-trip.
    #[test]
    fn material_raw_value_matches_the_sdk_headers_literal_enum_values() {
        use crate::VibrancyMaterial::*;
        let expected = [
            (Titlebar, 3),
            (Selection, 4),
            (Menu, 5),
            (Popover, 6),
            (Sidebar, 7),
            (HeaderView, 10),
            (Sheet, 11),
            (WindowBackground, 12),
            (HudWindow, 13),
            (FullScreenUi, 15),
            (Tooltip, 17),
            (ContentBackground, 18),
            (UnderWindowBackground, 21),
            (UnderPageBackground, 22),
        ];
        for (material, raw) in expected {
            assert_eq!(
                material_raw_value(material),
                raw,
                "{material:?} must map to AppKit's own NSVisualEffectMaterial raw value {raw}"
            );
        }
    }

    #[test]
    fn vibrancy_state_raw_values_are_distinct() {
        use crate::VibrancyState::*;
        let states = [FollowsWindowActiveState, Active, Inactive];
        let mut raw_values: Vec<NSInteger> = states.into_iter().map(state_raw_value).collect();
        raw_values.sort_unstable();
        raw_values.dedup();
        assert_eq!(raw_values.len(), states.len());
    }

    /// #558 vibrancy review round 12, Finding 1: `pin_edges_to_target`'s
    /// pre-anchor constraint constructor passes these raw values
    /// directly (`AppKit/NSLayoutConstraint.h`'s `NSLayoutAttribute`/
    /// `NSLayoutRelation` enums) — unlike `material_raw_value`'s own
    /// `match`, a typo'd free constant has no compile-time
    /// exhaustiveness check to catch it, so pin the real values and
    /// their pairwise distinctness directly.
    #[test]
    fn ns_layout_attribute_constants_match_appkit_raw_values() {
        assert_eq!(NS_LAYOUT_ATTRIBUTE_TOP, 3);
        assert_eq!(NS_LAYOUT_ATTRIBUTE_BOTTOM, 4);
        assert_eq!(NS_LAYOUT_ATTRIBUTE_LEADING, 5);
        assert_eq!(NS_LAYOUT_ATTRIBUTE_TRAILING, 6);
        assert_eq!(NS_LAYOUT_RELATION_EQUAL, 0);
        let mut edge_attributes = vec![
            NS_LAYOUT_ATTRIBUTE_TOP,
            NS_LAYOUT_ATTRIBUTE_BOTTOM,
            NS_LAYOUT_ATTRIBUTE_LEADING,
            NS_LAYOUT_ATTRIBUTE_TRAILING,
        ];
        edge_attributes.sort_unstable();
        edge_attributes.dedup();
        assert_eq!(
            edge_attributes.len(),
            4,
            "the four edge attributes pin_edges_to_target cycles through must be pairwise \
             distinct, or two of its four constraints would silently collapse into one"
        );
    }

    /// #558 vibrancy review round 12, Finding 2: every `VibrancyMaterial`
    /// variant's own documented minimum macOS version, cross-checked
    /// against AppKit's `NSVisualEffectView.Material` docs directly —
    /// pins the floors `select_available_material`'s own substitution
    /// decision relies on, independent of whatever OS actually runs
    /// this test.
    #[test]
    fn material_min_macos_version_matches_apples_documented_floors() {
        use crate::VibrancyMaterial::*;
        let expected = [
            (Titlebar, (10, 10)),
            (Selection, (10, 10)),
            (Menu, (10, 11)),
            (Popover, (10, 11)),
            (Sidebar, (10, 11)),
            (HeaderView, (10, 14)),
            (Sheet, (10, 14)),
            (WindowBackground, (10, 14)),
            (HudWindow, (10, 14)),
            (FullScreenUi, (10, 14)),
            (Tooltip, (10, 14)),
            (ContentBackground, (10, 14)),
            (UnderWindowBackground, (10, 14)),
            (UnderPageBackground, (10, 14)),
        ];
        for (material, min_version) in expected {
            assert_eq!(material_min_macos_version(material), min_version);
        }
    }

    /// #558 vibrancy review round 12, Finding 2 (fallback target
    /// corrected round 13 — see [`material_min_macos_version`]'s own
    /// doc for why `Sidebar` doesn't qualify): `UnderWindowBackground`
    /// — this crate's own `#[default]` — needs macOS 10.14.
    /// `select_available_material` must substitute `Titlebar` (10.10+,
    /// the real floor per AppKit's own SDK header) whenever the running
    /// OS doesn't meet a material's own minimum, and must leave every
    /// material untouched when it does. Exercised with an injected
    /// bool, independent of `os_at_least`'s real `NSProcessInfo` call,
    /// so both branches are actually reachable regardless of which
    /// macOS version happens to run this test.
    #[test]
    fn select_available_material_substitutes_titlebar_only_when_unsupported() {
        use crate::VibrancyMaterial::*;
        assert_eq!(
            select_available_material(UnderWindowBackground, true),
            UnderWindowBackground,
            "a supported material must pass through unchanged"
        );
        assert_eq!(
            select_available_material(UnderWindowBackground, false),
            Titlebar,
            "an unsupported material must fall back to Titlebar (10.10+, the real \
             floor per AppKit's own SDK header), not stay as-is and risk an \
             unsupported setMaterial: raw value"
        );
        // Titlebar itself is this crate's own floor — substituting it for
        // itself when already unsupported would be a no-op bug hiding
        // behind a passing assertion above, so pin it directly too.
        assert_eq!(select_available_material(Titlebar, false), Titlebar);
        // Sidebar (10.11+, round 12's original — wrong — fallback target)
        // must itself be substituted away on an OS that predates 10.11,
        // not used as a fallback: this is the exact bug review round 13
        // caught (a 10.10 system requesting the default material would
        // have been handed Sidebar, itself unsupported there).
        assert_eq!(select_available_material(Sidebar, false), Titlebar);
    }

    /// #558 vibrancy review round 12, Finding 2: `effective_material`
    /// must never panic — this is the one point in the chain that makes
    /// a real `NSProcessInfo` call (`os_at_least`), off whatever thread
    /// `cargo test` happens to run this on (safe: unlike
    /// `NSApplication`/`NSMenu`/`NSStatusBar`, `NSProcessInfo` is plain
    /// Foundation, not AppKit, and carries no main-thread requirement).
    /// `Titlebar`'s own minimum (10.10, corrected round 13) predates
    /// every macOS this crate could plausibly be compiled for and
    /// actually run on, so it must always come back unchanged — proving
    /// the real OS check doesn't misfire on the oldest-possible floor.
    #[test]
    fn effective_material_never_substitutes_a_material_already_at_the_crates_own_floor() {
        use crate::VibrancyMaterial::Titlebar;
        assert_eq!(effective_material(Titlebar), Titlebar);
    }
}
