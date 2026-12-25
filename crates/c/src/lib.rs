//! C/C++ bindings for mikui — handle-based, runtime-backed.
//!
//! Sprint 4 rewrite: replaces the v0.4.x flat `add_view` / `add_text` /
//! `add_button` shape with the nested handle-based FFI promised in the
//! README. Every binding now builds into the same
//! [`mikui_runtime::AppTree`] every other binding consumes:
//!
//! ```c
//! MikuiApp* app = mikui_app_new();
//! MikuiNodeId root = mikui_app_root(app);
//! MikuiNodeId header = mikui_app_view_child(app, root, "border-b");
//! mikui_app_text_child(app, header, "Title", MIKUI_TEXT_HEADING_1, "text-xl");
//!
//! MikuiActionId on_click = mikui_app_register_callback(app, &my_callback, NULL);
//! mikui_app_button_child(app, header, "OK", MIKUI_BUTTON_PRIMARY, "", on_click);
//!
//! mikui_app_run_console(app);
//! mikui_app_free(app);
//! ```
//!
//! ### Safety, audit, and CI re-entry
//!
//! Every `unsafe` block carries an explicit `// SAFETY:` annotation per the
//! Sprint 4 Phase 1.1 audit fold-in. With those annotations + the
//! `not_unsafe_ptr_arg_deref` lint cleared by the handle shape, `mikui-c`
//! re-enters the clippy + build-release CI jobs in this PR (issue #51
//! acceptance criterion #13).

#![allow(clippy::missing_safety_doc)] // every `unsafe fn` carries an inline SAFETY comment

use std::any::Any;
use std::cell::{Cell, RefCell};
use std::ffi::{c_char, c_int, c_void, CStr, CString};
use std::panic::AssertUnwindSafe;
use std::ptr;
use std::rc::Rc;

use mikui_core::state::{Engine, StateId};
use mikui_runtime::interact::{self, InteractError, ResolveError, Selector};
use mikui_runtime::{
    ActionId, AppTree, ButtonVariant, ImageFit, ImageSource, NodeId, StyleClass, TextVariant,
    TextureHandle,
};

/// Opaque app handle. The runtime tree lives inside a `RefCell` so the FFI
/// can mutate it through `*mut MikuiApp` without taking a Rust `&mut` across
/// the boundary.
pub struct MikuiApp {
    tree: RefCell<AppTree>,
    /// Foreign callbacks the host registered through
    /// [`mikui_app_register_callback`]. Indexed by `ActionId.index()`.
    /// Generation is stored alongside so we can ignore stale fires.
    callbacks: RefCell<Vec<Option<ForeignCallback>>>,
    /// The application's states.
    engine: Engine,
}

struct ForeignCallback {
    func: extern "C" fn(*mut c_void),
    user_data: *mut c_void,
    generation: u32,
}

/// `repr(C)` mirror of `mikui_runtime::NodeId`. Carries the two `u32`s the
/// runtime uses to detect use-after-free.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct MikuiNodeId {
    pub index: u32,
    pub generation: u32,
}

impl From<NodeId> for MikuiNodeId {
    fn from(id: NodeId) -> Self {
        Self {
            index: id.index(),
            generation: id.generation(),
        }
    }
}

impl From<MikuiNodeId> for NodeId {
    fn from(id: MikuiNodeId) -> Self {
        NodeId::from_raw(id.index, id.generation)
    }
}

/// `repr(C)` mirror of `mikui_runtime::ActionId`.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct MikuiActionId {
    pub index: u32,
    pub generation: u32,
}

impl From<ActionId> for MikuiActionId {
    fn from(id: ActionId) -> Self {
        Self {
            index: id.index(),
            generation: id.generation(),
        }
    }
}

impl From<MikuiActionId> for ActionId {
    fn from(id: MikuiActionId) -> Self {
        ActionId::from_raw(id.index, id.generation)
    }
}

/// `repr(C)` mirror of `mikui_runtime::interact::Selector<'_>` (#592). `kind`
/// is one of the `MIKUI_SELECTOR_*` constants below — a plain `c_int`, not a
/// native C enum: those constants mirror `MIKUI_BUTTON_*`/`MIKUI_TEXT_*`'s
/// own shape rather than a real enum type, because this value comes *from*
/// arbitrary C input rather than only ever being produced by this crate —
/// an out-of-range discriminant on an actual Rust enum read off the FFI
/// boundary is undefined behaviour the moment it's matched on, where an
/// unrecognized `c_int` is just a value `read_selector` rejects with an
/// ordinary error.
///
/// `text` is read for `_LABEL`/`_PLACEHOLDER`/`_CLASS`; `id` for `_ID`. The
/// field that `kind` doesn't select is ignored.
#[repr(C)]
#[derive(Debug, Clone, Copy)]
pub struct MikuiSelector {
    pub kind: c_int,
    pub text: *const c_char,
    pub id: MikuiNodeId,
}

// Selector kind constants for C.
#[no_mangle]
pub static MIKUI_SELECTOR_LABEL: c_int = 0;
#[no_mangle]
pub static MIKUI_SELECTOR_PLACEHOLDER: c_int = 1;
#[no_mangle]
pub static MIKUI_SELECTOR_CLASS: c_int = 2;
#[no_mangle]
pub static MIKUI_SELECTOR_ID: c_int = 3;

/// Status codes returned through [`MikuiResult::code`].
///
/// Variant names are prefixed with `Mikui` in Rust so cbindgen's
/// ScreamingSnakeCase rename emits them as the v0.4.x-stable
/// `MIKUI_SUCCESS` / `MIKUI_INVALID_PARAMETER` / … C-header forms.
#[repr(C)]
#[derive(Debug, Clone, Copy)]
pub enum MikuiErrorCode {
    MikuiSuccess = 0,
    MikuiInitializationFailed = 1,
    MikuiInvalidParameter = 2,
    MikuiRuntimeError = 3,
    MikuiOutOfMemory = 4,
    /// `mikui_app_press`/`_set_value`/`_set_focus` (#592): the selector
    /// matched zero live nodes. Values 0–4 are stable from before this PR;
    /// 5–9 are additive and mirror `mikui_runtime::interact::ResolveError`/
    /// `InteractError` one-to-one so a caller can branch on the reason
    /// without string-matching `MikuiResult::message`.
    MikuiSelectorNotFound = 5,
    /// The selector matched more than one live node — see
    /// `MikuiResult::message` for which (`ResolveError::Ambiguous`'s
    /// `Display` lists every matching id).
    MikuiSelectorAmbiguous = 6,
    /// The resolved node exists but isn't the kind the operation needs
    /// (e.g. `_set_value` against a selector that resolved to a `Button`).
    MikuiWrongNodeKind = 7,
    /// The resolved node is disabled.
    MikuiNodeDisabled = 8,
    /// `mikui_app_press` resolved a real, enabled `Button`, but it has no
    /// `on_press` registered.
    MikuiNoAction = 9,
}

#[repr(C)]
pub struct MikuiResult {
    pub code: MikuiErrorCode,
    pub message: *const c_char,
}

impl MikuiResult {
    fn success() -> Self {
        Self {
            code: MikuiErrorCode::MikuiSuccess,
            message: ptr::null(),
        }
    }

    fn error(code: MikuiErrorCode, message: &str) -> Self {
        // `CString::new` only fails on an interior NUL; fall back to an empty
        // C string rather than the prior nested `CString::new(...).unwrap()`,
        // which carried its own (unreachable, but real) panic path. Ordinary
        // error construction now has no panic path from the `CString`
        // fallback.
        let c_message = CString::new(message).unwrap_or_default();
        Self {
            code,
            message: c_message.into_raw(),
        }
    }

    /// Free `self.message` without handing it back across the FFI boundary.
    /// For a wrapper that only has a bare sentinel to return (`MikuiNodeId`/
    /// `MikuiActionId`, never a `MikuiResult`) and therefore has no way to
    /// hand an allocated error message to its caller at all — `message`
    /// came from `CString::into_raw` inside `error()` above, so it must be
    /// reclaimed here or it leaks for good (the caller never even sees the
    /// pointer to free it through `mikui_free_error_message`).
    fn discard(self) {
        if !self.message.is_null() {
            // SAFETY: `self.message`, when non-NULL, was always produced by
            // `CString::into_raw` in `error()` above, and `self` (the only
            // owner) is being consumed by this call.
            unsafe {
                let _ = CString::from_raw(self.message as *mut c_char);
            }
        }
    }
}

/// Allocation-free `MikuiResult` returned from the panic-recovery path of an
/// `extern "C"` wrapper. Unlike [`MikuiResult::error`] it never calls
/// `CString::new`/`into_raw`, so it cannot itself allocate or fail while we
/// are already unwinding out of a caught panic.
fn panic_result() -> MikuiResult {
    MikuiResult {
        code: MikuiErrorCode::MikuiRuntimeError,
        message: ptr::null(),
    }
}

/// Run an exported FFI body under [`std::panic::catch_unwind`] so a Rust
/// panic can never unwind across the `extern "C"` boundary (which is
/// undefined behaviour). On a caught panic we emit best-effort static-message
/// logging — itself contained in a nested `catch_unwind` so a logging failure
/// cannot escape — and return the type-appropriate, allocation-free
/// `fallback` value.
///
/// This protects against Rust panics using the unwind runtime inside mikui's
/// own Rust body. It does **not** catch process aborts, foreign-language
/// exceptions, or a panic/exception crossing an `extern "C"` callback
/// boundary; those remain outside `catch_unwind`'s guarantee.
fn ffi_guard<T>(fallback: T, body: impl FnOnce() -> T) -> T {
    let result = std::panic::catch_unwind(AssertUnwindSafe(|| {
        // `#[cfg(test)]`-only injection hook — absent from release/public
        // builds, so it adds no exported symbol and no runtime cost there.
        #[cfg(test)]
        test_panic::maybe_inject();
        body()
    }));
    match result {
        Ok(value) => value,
        Err(_) => {
            log_ffi_panic();
            fallback
        }
    }
}

/// Best-effort logging from the panic-recovery path. Static message only —
/// the panic payload is never formatted into an allocation here — and the
/// whole call is wrapped in a nested `catch_unwind` so a failure in the
/// logging path itself cannot unwind across the C ABI.
fn log_ffi_panic() {
    let _ = std::panic::catch_unwind(|| {
        eprintln!("mikui-c: caught a Rust panic at the FFI boundary; returning fallback value");
    });
}

/// `#[cfg(test)]`-only panic-injection hook. Lets the panic-safety tests
/// trigger a synthetic Rust panic *inside* a wrapper (after entry, before
/// normal return) without a Cargo feature or any release-build footprint.
#[cfg(test)]
mod test_panic {
    use std::cell::Cell;

    thread_local! {
        static ARMED: Cell<bool> = const { Cell::new(false) };
    }

    /// Arm the next `maybe_inject` call on this thread to panic once.
    pub(super) fn arm() {
        ARMED.with(|c| c.set(true));
    }

    /// Panic once if armed, disarming first so the recovery path cannot
    /// re-enter the injection on this thread.
    pub(super) fn maybe_inject() {
        if ARMED.with(|c| c.replace(false)) {
            panic!("injected synthetic FFI panic (test only)");
        }
    }
}

/// Sentinel `MikuiNodeId` returned when an FFI call fails. The host can also
/// check `MikuiResult` for the message.
fn invalid_node() -> MikuiNodeId {
    MikuiNodeId {
        index: u32::MAX,
        generation: u32::MAX,
    }
}

fn invalid_action() -> MikuiActionId {
    MikuiActionId {
        index: u32::MAX,
        generation: u32::MAX,
    }
}

// -------------------------------------------------------------------------
// App lifecycle
// -------------------------------------------------------------------------

/// Create a new mikui application.
#[no_mangle]
pub extern "C" fn mikui_app_new() -> *mut MikuiApp {
    ffi_guard(ptr::null_mut(), || {
        let app = MikuiApp {
            tree: RefCell::new(AppTree::new()),
            callbacks: RefCell::new(Vec::new()),
            // A registered engine leaves a reference with the thread that
            // made it, and the host may free the app on another one.
            engine: Engine::unregistered(),
        };
        Box::into_raw(Box::new(app))
    })
}

/// Free a mikui application. Each state's `release` is called once, before
/// anything else of the application is freed.
#[no_mangle]
pub unsafe extern "C" fn mikui_app_free(app: *mut MikuiApp) {
    ffi_guard((), || {
        if app.is_null() {
            return;
        }
        // The states go first, while the app is whole: a `release` may call it.
        // SAFETY: `app` was produced by `mikui_app_new` and is not yet freed.
        unsafe { &*app }.engine.close();
        // SAFETY: `app` was produced by `Box::into_raw` in `mikui_app_new` and
        // the host is responsible for calling `mikui_app_free` exactly once. We
        // reconstruct the Box and drop it.
        unsafe {
            let _ = Box::from_raw(app);
        }
    })
}

/// Return the root `NodeId` so the host can attach children to the runtime
/// tree without exposing the synthetic root constant.
#[no_mangle]
pub unsafe extern "C" fn mikui_app_root(app: *const MikuiApp) -> MikuiNodeId {
    ffi_guard(invalid_node(), || {
        if app.is_null() {
            return invalid_node();
        }
        // SAFETY: caller guarantees `app` was produced by `mikui_app_new` and
        // has not been freed. We only borrow immutably here.
        let app_ref = unsafe { &*app };
        app_ref.tree.borrow().root().into()
    })
}

// -------------------------------------------------------------------------
// Node construction — handle-based, nested
// -------------------------------------------------------------------------

unsafe fn read_class(class_name: *const c_char) -> Result<String, MikuiResult> {
    if class_name.is_null() {
        return Ok(String::new());
    }
    // SAFETY: caller guarantees `class_name` is either NULL (checked above)
    // or a valid pointer to a NUL-terminated C string that outlives this call.
    let cstr = unsafe { CStr::from_ptr(class_name) };
    cstr.to_str().map(|s| s.to_string()).map_err(|_| {
        MikuiResult::error(MikuiErrorCode::MikuiInvalidParameter, "Invalid class name")
    })
}

unsafe fn read_str(ptr: *const c_char, name: &str) -> Result<String, MikuiResult> {
    if ptr.is_null() {
        return Err(MikuiResult::error(
            MikuiErrorCode::MikuiInvalidParameter,
            &format!("{name} pointer is null"),
        ));
    }
    // SAFETY: caller guarantees `ptr` is a valid pointer to a NUL-terminated
    // C string that outlives this call.
    let cstr = unsafe { CStr::from_ptr(ptr) };
    cstr.to_str().map(|s| s.to_string()).map_err(|_| {
        MikuiResult::error(
            MikuiErrorCode::MikuiInvalidParameter,
            &format!("Invalid {name}"),
        )
    })
}

/// Like [`read_str`], but a NULL `ptr` is `Ok(None)` rather than an error —
/// for an argument that is genuinely optional (e.g. `TextFieldProps::id`),
/// not merely defaulted to empty the way `read_class` treats a NULL class.
unsafe fn read_opt_str(ptr: *const c_char, name: &str) -> Result<Option<String>, MikuiResult> {
    if ptr.is_null() {
        return Ok(None);
    }
    // SAFETY: see `read_str`.
    unsafe { read_str(ptr, name) }.map(Some)
}

/// Like [`read_str`], but for a raw `bytes`/`bytes_len` buffer rather than a
/// NUL-terminated C string — `Image`'s encoded-bytes source needs arbitrary
/// bytes (PNG/WebP routinely contain embedded NUL bytes), so a `c_char*`
/// read via `strlen` would silently truncate. NULL `ptr` is always an
/// error, even when `len == 0` — there is no such thing as a valid
/// empty-bytes image.
unsafe fn read_bytes(ptr: *const u8, len: usize) -> Result<Vec<u8>, MikuiResult> {
    if ptr.is_null() {
        return Err(MikuiResult::error(
            MikuiErrorCode::MikuiInvalidParameter,
            "bytes pointer is null",
        ));
    }
    // SAFETY: caller guarantees `ptr` points to `len` readable, initialized
    // bytes that outlive this call.
    let slice = unsafe { std::slice::from_raw_parts(ptr, len) };
    Ok(slice.to_vec())
}

/// Owned backing storage for a [`MikuiSelector`] read off the C side.
/// `mikui_runtime::interact::Selector<'a>` borrows `&'a str`, so the owned
/// `String` for a text-based selector has to outlive the `Selector` built
/// from it — [`read_selector`] produces one of these, the caller holds it
/// for the duration of the call, and builds the actual `Selector<'_>` via
/// [`OwnedSelector::as_selector`] right before passing it to `interact::*`.
enum OwnedSelector {
    Label(String),
    Placeholder(String),
    Class(String),
    Id(NodeId),
}

impl OwnedSelector {
    fn as_selector(&self) -> Selector<'_> {
        match self {
            Self::Label(s) => Selector::Label(s),
            Self::Placeholder(s) => Selector::Placeholder(s),
            Self::Class(s) => Selector::Class(s),
            Self::Id(id) => Selector::Id(*id),
        }
    }
}

/// Read a [`MikuiSelector`] into an [`OwnedSelector`], validating `kind`
/// against the `MIKUI_SELECTOR_*` constants (see [`MikuiSelector`]'s own
/// doc for why `kind` is a plain `c_int` rather than a native C enum).
unsafe fn read_selector(selector: MikuiSelector) -> Result<OwnedSelector, MikuiResult> {
    if selector.kind == MIKUI_SELECTOR_LABEL {
        // SAFETY: caller guarantees `selector.text` is a valid pointer to a
        // NUL-terminated C string that outlives this call (checked by
        // `read_str`, which also rejects NULL).
        unsafe { read_str(selector.text, "selector text") }.map(OwnedSelector::Label)
    } else if selector.kind == MIKUI_SELECTOR_PLACEHOLDER {
        // SAFETY: see above.
        unsafe { read_str(selector.text, "selector text") }.map(OwnedSelector::Placeholder)
    } else if selector.kind == MIKUI_SELECTOR_CLASS {
        // SAFETY: see above.
        unsafe { read_str(selector.text, "selector text") }.map(OwnedSelector::Class)
    } else if selector.kind == MIKUI_SELECTOR_ID {
        Ok(OwnedSelector::Id(selector.id.into()))
    } else {
        Err(MikuiResult::error(
            MikuiErrorCode::MikuiInvalidParameter,
            "invalid selector kind",
        ))
    }
}

/// Validate that `parent` references a live node in the tree. Returns
/// `false` if the slot is empty or the generation counter is stale.
///
/// Every child constructor MUST call this before dispatching into the
/// `_unchecked` push helpers — the runtime's `alloc_and_attach` asserts
/// on invalid parents, and a panic across `extern "C"` is undefined
/// behaviour. The generation counter is the entire reason `NodeId` is a
/// pair instead of a bare `u32`; this is where the guard pays off.
fn parent_is_live(tree: &AppTree, parent: MikuiNodeId) -> bool {
    tree.get(parent.into()).is_some()
}

/// Append a `View` under `parent`. Returns the new node's id, or
/// `MikuiNodeId{index=UINT_MAX, generation=UINT_MAX}` on error.
#[no_mangle]
pub unsafe extern "C" fn mikui_app_view_child(
    app: *mut MikuiApp,
    parent: MikuiNodeId,
    class_name: *const c_char,
) -> MikuiNodeId {
    ffi_guard(invalid_node(), || {
        if app.is_null() {
            return invalid_node();
        }
        // SAFETY: `app` is non-null and was produced by `mikui_app_new`. A
        // shared reference is enough — every field is a `RefCell` — and
        // using one matters here (#562 follow-up): a foreign callback
        // registered on a button in the tree this call builds can itself
        // reenter `mikui_app_view_child`/`_text_child`/`_button_child`/
        // `_register_callback` on the SAME `app` pointer, e.g. via real
        // console dispatch's reentrant hook, which keeps its own `&MikuiApp`
        // live across the callback. A bare `&mut MikuiApp` here would alias
        // that still-on-the-stack shared reference — undefined behaviour,
        // not merely confusing, regardless of whether anything actually
        // overlaps. See `mikui_app_remove_node`, fixed the same way earlier.
        let app_ref = unsafe { &*app };
        let class = match unsafe { read_class(class_name) } {
            Ok(c) => c,
            Err(_) => return invalid_node(),
        };
        let style = StyleClass::from_str(class);
        if style.parse().is_err() {
            return invalid_node();
        }
        // P1 guard (Codex round 8): refuse stale or fabricated parent handles
        // before reaching the runtime's `assert!`-on-invalid-parent path. A
        // panic across `extern "C"` is undefined behaviour.
        let mut tree = app_ref.tree.borrow_mut();
        if !parent_is_live(&tree, parent) {
            return invalid_node();
        }
        let id = tree.push_view_unchecked(parent.into(), style);
        id.into()
    })
}

/// Append a `ScrollArea` under `parent` (#339) — a viewport-clipping
/// container. Mirrors [`mikui_app_view_child`] exactly; the only
/// difference is the `NodeKind` tag a layout engine/renderer dispatches
/// on. Returns the new node's id, or `MikuiNodeId{index=UINT_MAX,
/// generation=UINT_MAX}` on error.
#[no_mangle]
pub unsafe extern "C" fn mikui_app_scroll_area_child(
    app: *mut MikuiApp,
    parent: MikuiNodeId,
    class_name: *const c_char,
) -> MikuiNodeId {
    ffi_guard(invalid_node(), || {
        if app.is_null() {
            return invalid_node();
        }
        // SAFETY: see `mikui_app_view_child`.
        let app_ref = unsafe { &*app };
        let class = match unsafe { read_class(class_name) } {
            Ok(c) => c,
            Err(_) => return invalid_node(),
        };
        let style = StyleClass::from_str(class);
        if style.parse().is_err() {
            return invalid_node();
        }
        // P1 guard (Codex round 8): see `mikui_app_view_child`.
        let mut tree = app_ref.tree.borrow_mut();
        if !parent_is_live(&tree, parent) {
            return invalid_node();
        }
        let id = tree.push_scroll_area_unchecked(parent.into(), style);
        id.into()
    })
}

/// Append a `Text` under `parent`.
#[no_mangle]
pub unsafe extern "C" fn mikui_app_text_child(
    app: *mut MikuiApp,
    parent: MikuiNodeId,
    content: *const c_char,
    variant: c_int,
    class_name: *const c_char,
) -> MikuiNodeId {
    ffi_guard(invalid_node(), || {
        if app.is_null() {
            return invalid_node();
        }
        // SAFETY: see `mikui_app_view_child`.
        let app_ref = unsafe { &*app };
        let content = match unsafe { read_str(content, "content") } {
            Ok(s) => s,
            Err(_) => return invalid_node(),
        };
        let class = match unsafe { read_class(class_name) } {
            Ok(c) => c,
            Err(_) => return invalid_node(),
        };
        let variant = match TextVariant::from_ffi(variant) {
            Ok(v) => v,
            Err(_) => return invalid_node(),
        };
        let style = StyleClass::from_str(class);
        if style.parse().is_err() {
            return invalid_node();
        }
        // P1 guard (Codex round 8): see `mikui_app_view_child`.
        let mut tree = app_ref.tree.borrow_mut();
        if !parent_is_live(&tree, parent) {
            return invalid_node();
        }
        let id = tree.push_text_unchecked(parent.into(), content, variant, style);
        id.into()
    })
}

/// Append an enabled `Button` under `parent`. Pass `MikuiActionId{UINT_MAX,
/// UINT_MAX}` for no callback, or an id from [`mikui_app_register_callback`].
/// This original six-argument entry point preserves its C ABI and semantics.
#[no_mangle]
pub unsafe extern "C" fn mikui_app_button_child(
    app: *mut MikuiApp,
    parent: MikuiNodeId,
    label: *const c_char,
    variant: c_int,
    class_name: *const c_char,
    on_press: MikuiActionId,
) -> MikuiNodeId {
    // SAFETY: identical pointer requirements to the disabled-aware entry point.
    unsafe {
        mikui_app_button_child_with_disabled(app, parent, label, variant, class_name, on_press, 0)
    }
}

/// Append a `Button` with an explicit disabled state. Zero means enabled;
/// any nonzero `disabled` value means disabled. Disabled buttons dim and do
/// not activate through UI input, even when `on_press` is registered. Direct
/// calls to `mikui_app_fire_action` still invoke registered actions.
#[no_mangle]
pub unsafe extern "C" fn mikui_app_button_child_with_disabled(
    app: *mut MikuiApp,
    parent: MikuiNodeId,
    label: *const c_char,
    variant: c_int,
    class_name: *const c_char,
    on_press: MikuiActionId,
    disabled: c_int,
) -> MikuiNodeId {
    ffi_guard(invalid_node(), || {
        if app.is_null() {
            return invalid_node();
        }
        // SAFETY: see `mikui_app_view_child`.
        let app_ref = unsafe { &*app };
        let label = match unsafe { read_str(label, "label") } {
            Ok(s) => s,
            Err(_) => return invalid_node(),
        };
        let class = match unsafe { read_class(class_name) } {
            Ok(c) => c,
            Err(_) => return invalid_node(),
        };
        let variant = match ButtonVariant::from_ffi(variant) {
            Ok(v) => v,
            Err(_) => return invalid_node(),
        };
        let style = StyleClass::from_str(class);
        if style.parse().is_err() {
            return invalid_node();
        }
        let action = if on_press == invalid_action() {
            None
        } else {
            Some(on_press.into())
        };
        // P1 guard (Codex round 8): see `mikui_app_view_child`.
        let mut tree = app_ref.tree.borrow_mut();
        if !parent_is_live(&tree, parent) {
            return invalid_node();
        }
        let id = tree.push_button_with_disabled_unchecked(
            parent.into(),
            label,
            variant,
            style,
            action,
            disabled != 0,
        );
        id.into()
    })
}

/// Append a `TextField` under `parent` (#592 follow-up to #312's runtime
/// shape): the node kind [`mikui_app_set_value`]/[`mikui_app_set_focus`]
/// operate on. Pass NULL for `id` to render no HTML `id` attribute (see
/// [`mikui_runtime::TextFieldProps::id`]); every other string argument
/// follows [`mikui_app_view_child`]'s NULL-is-empty convention.
#[allow(clippy::too_many_arguments)] // mirrors `mikui_app_button_child_with_disabled`'s own escape hatch.
#[no_mangle]
pub unsafe extern "C" fn mikui_app_text_field_child(
    app: *mut MikuiApp,
    parent: MikuiNodeId,
    value: *const c_char,
    placeholder: *const c_char,
    class_name: *const c_char,
    disabled: c_int,
    invalid: c_int,
    id: *const c_char,
) -> MikuiNodeId {
    ffi_guard(invalid_node(), || {
        if app.is_null() {
            return invalid_node();
        }
        // SAFETY: see `mikui_app_view_child`.
        let app_ref = unsafe { &*app };
        // Every `Err` branch below discards the message `MikuiResult`
        // without freeing it, same as `mikui_app_resolve` — this function
        // returns a bare `MikuiNodeId`, so the message has no way to reach
        // the caller and must be freed here instead (`MikuiResult::discard`).
        let value = match unsafe { read_class(value) } {
            Ok(s) => s,
            Err(e) => {
                e.discard();
                return invalid_node();
            }
        };
        let placeholder = match unsafe { read_class(placeholder) } {
            Ok(s) => s,
            Err(e) => {
                e.discard();
                return invalid_node();
            }
        };
        let class = match unsafe { read_class(class_name) } {
            Ok(c) => c,
            Err(e) => {
                e.discard();
                return invalid_node();
            }
        };
        let id = match unsafe { read_opt_str(id, "id") } {
            Ok(id) => id,
            Err(e) => {
                e.discard();
                return invalid_node();
            }
        };
        let style = StyleClass::from_str(class);
        if style.parse().is_err() {
            return invalid_node();
        }
        // P1 guard (Codex round 8): see `mikui_app_view_child`.
        let mut tree = app_ref.tree.borrow_mut();
        if !parent_is_live(&tree, parent) {
            return invalid_node();
        }
        let node_id = tree.push_text_field_unchecked(
            parent.into(),
            value,
            placeholder,
            style,
            disabled != 0,
            invalid != 0,
            id,
        );
        node_id.into()
    })
}

/// Append an `Image` under `parent`, sourced from already-encoded PNG or
/// WebP `bytes` (#320, mirroring `mikui_core::components::Image::
/// from_encoded` at the FFI layer). Sniffs the format and decodes once to
/// recover width/height, exactly like the Rust builder — `bytes` itself
/// (not the decoded pixels) becomes the node's source, so a backend with
/// its own decoder never pays for a redundant decode. Returns
/// `invalid_node()` if `bytes` does not decode as a recognized format, or
/// if `fit` is not one of the `MIKUI_IMAGE_FIT_*` constants.
#[no_mangle]
pub unsafe extern "C" fn mikui_app_image_child_from_bytes(
    app: *mut MikuiApp,
    parent: MikuiNodeId,
    bytes: *const u8,
    bytes_len: usize,
    fit: c_int,
    class_name: *const c_char,
) -> MikuiNodeId {
    ffi_guard(invalid_node(), || {
        if app.is_null() {
            return invalid_node();
        }
        // SAFETY: see `mikui_app_view_child`.
        let app_ref = unsafe { &*app };
        // Every `Err` branch below discards the message `MikuiResult`
        // without freeing it, same as `mikui_app_text_field_child` — this
        // function returns a bare `MikuiNodeId`, so the message has no way
        // to reach the caller and must be freed here instead
        // (`MikuiResult::discard`).
        let bytes = match unsafe { read_bytes(bytes, bytes_len) } {
            Ok(b) => b,
            Err(e) => {
                e.discard();
                return invalid_node();
            }
        };
        let class = match unsafe { read_class(class_name) } {
            Ok(c) => c,
            Err(e) => {
                e.discard();
                return invalid_node();
            }
        };
        let fit = match ImageFit::from_ffi(fit) {
            Ok(f) => f,
            Err(_) => return invalid_node(),
        };
        let style = StyleClass::from_str(class);
        if style.parse().is_err() {
            return invalid_node();
        }
        let format = match mikui_core::image::sniff_format(&bytes) {
            Ok(f) => f,
            Err(_) => return invalid_node(),
        };
        let decoded = match mikui_core::image::decode_rgba8(&bytes, format) {
            Ok(d) => d,
            Err(_) => return invalid_node(),
        };
        let source = ImageSource::Encoded { format, bytes };
        // P1 guard (Codex round 8): see `mikui_app_view_child`.
        let mut tree = app_ref.tree.borrow_mut();
        if !parent_is_live(&tree, parent) {
            return invalid_node();
        }
        let id = tree.push_image_unchecked(
            parent.into(),
            source,
            fit,
            decoded.width,
            decoded.height,
            style,
        );
        id.into()
    })
}

/// Append an `Image` under `parent`, sourced from a GPU texture the host
/// already registered with its own renderer (#320, mirroring
/// `mikui_core::components::Image::from_texture` at the FFI layer — this
/// crate never touches a real GPU resource to ask a texture its size).
/// `width`/`height` are the host's own. Returns `invalid_node()` if `fit`
/// is not one of the `MIKUI_IMAGE_FIT_*` constants.
#[no_mangle]
pub unsafe extern "C" fn mikui_app_image_child_from_texture(
    app: *mut MikuiApp,
    parent: MikuiNodeId,
    texture_handle: u64,
    width: u32,
    height: u32,
    fit: c_int,
    class_name: *const c_char,
) -> MikuiNodeId {
    ffi_guard(invalid_node(), || {
        if app.is_null() {
            return invalid_node();
        }
        // SAFETY: see `mikui_app_view_child`.
        let app_ref = unsafe { &*app };
        // Every `Err` branch below discards the message `MikuiResult`
        // without freeing it, same as `mikui_app_text_field_child` — this
        // function returns a bare `MikuiNodeId`, so the message has no way
        // to reach the caller and must be freed here instead
        // (`MikuiResult::discard`).
        let class = match unsafe { read_class(class_name) } {
            Ok(c) => c,
            Err(e) => {
                e.discard();
                return invalid_node();
            }
        };
        let fit = match ImageFit::from_ffi(fit) {
            Ok(f) => f,
            Err(_) => return invalid_node(),
        };
        let style = StyleClass::from_str(class);
        if style.parse().is_err() {
            return invalid_node();
        }
        // P1 guard (Codex round 8): see `mikui_app_view_child`.
        let mut tree = app_ref.tree.borrow_mut();
        if !parent_is_live(&tree, parent) {
            return invalid_node();
        }
        let id = tree.push_image_unchecked(
            parent.into(),
            ImageSource::Texture(TextureHandle(texture_handle)),
            fit,
            width,
            height,
            style,
        );
        id.into()
    })
}

/// Remove `node` and every descendant from the tree, unregistering any
/// action a removed `Button` held (#83) that no other node names. Returns `MikuiErrorCode::
/// MikuiSuccess` on success, or `MikuiErrorCode::MikuiInvalidParameter` if
/// `node` is stale/missing or names the root (the root has no parent to
/// detach from and the tree always carries exactly one).
#[no_mangle]
pub unsafe extern "C" fn mikui_app_remove_node(
    app: *mut MikuiApp,
    node: MikuiNodeId,
) -> MikuiResult {
    ffi_guard(panic_result(), || {
        if app.is_null() {
            return MikuiResult::error(
                MikuiErrorCode::MikuiInvalidParameter,
                "App pointer is null",
            );
        }
        // SAFETY: caller guarantees `app` was produced by `mikui_app_new`.
        // A shared reference is enough — every field is a `RefCell`, and a
        // bare `&mut MikuiApp` here would alias a `&MikuiApp` an outer,
        // still-on-the-stack call (e.g. `mikui_app_fire_action` invoking a
        // callback that itself calls `mikui_app_remove_node` on the same
        // `app` pointer — removing a row from its own delete-button
        // handler) already holds.
        let app_ref = unsafe { &*app };
        let removed = {
            let mut tree = app_ref.tree.borrow_mut();
            tree.remove_node(node.into()).is_some()
        };
        if !removed {
            return MikuiResult::error(
                MikuiErrorCode::MikuiInvalidParameter,
                "node id is stale, missing, or the root",
            );
        }
        // The runtime already unregistered any action a removed Button
        // held (bumping its slot generation) — drop this binding's own
        // foreign-callback entry for it too, so `user_data` doesn't sit
        // referenced indefinitely and a later `mikui_app_fire_action` on
        // the id can't resolve a once-removed slot's entry if it is ever
        // reached before that call's own liveness check (belt + braces;
        // see `mikui_app_fire_action`).
        sweep_stale_callbacks(app_ref);
        MikuiResult::success()
    })
}

/// Drop every `callbacks` table entry whose `ActionId` no longer resolves
/// in the runtime's [`mikui_runtime::ActionRegistry`] (#83). Called after a
/// successful `mikui_app_remove_node` — the removal may have unregistered
/// one or more `Button.on_press` ids (the subtree root's own, plus any
/// descendant's), and this binding has no cheaper way to learn which
/// indices those were than to ask the registry directly via
/// [`mikui_runtime::ActionRegistry::contains`].
fn sweep_stale_callbacks(app_ref: &MikuiApp) {
    let tree = app_ref.tree.borrow();
    let actions = tree.actions();
    let mut callbacks = app_ref.callbacks.borrow_mut();
    for (idx, slot) in callbacks.iter_mut().enumerate() {
        if let Some(cb) = slot {
            if !actions.contains(ActionId::from_raw(idx as u32, cb.generation)) {
                *slot = None;
            }
        }
    }
}

// -------------------------------------------------------------------------
// Action callbacks — binding-owned table keyed by ActionId
// -------------------------------------------------------------------------

/// Register a C function as a callback. The returned [`MikuiActionId`] is
/// what `mikui_app_button_child` accepts; firing the action invokes
/// `func(user_data)` exactly once.
///
/// The host is responsible for `user_data` lifetime — mikui never frees it.
#[no_mangle]
pub unsafe extern "C" fn mikui_app_register_callback(
    app: *mut MikuiApp,
    func: Option<extern "C" fn(*mut c_void)>,
    user_data: *mut c_void,
) -> MikuiActionId {
    ffi_guard(invalid_action(), || {
        if app.is_null() {
            return invalid_action();
        }
        let Some(func) = func else {
            return invalid_action();
        };
        // SAFETY: see `mikui_app_view_child` — same reentrancy hazard, same
        // fix: a shared reference, relying on `tree`/`callbacks` both being
        // `RefCell`s.
        let app_ref = unsafe { &*app };

        // Allocate a stable id on the runtime side ("remote" registration —
        // the closure stays on the C side, the runtime just owns the handle).
        let id = app_ref.tree.borrow_mut().actions_mut().register_remote();

        // Stash the C callback in our parallel table keyed by ActionId.index().
        let mut callbacks = app_ref.callbacks.borrow_mut();
        let idx = id.index() as usize;
        if callbacks.len() <= idx {
            callbacks.resize_with(idx + 1, || None);
        }
        callbacks[idx] = Some(ForeignCallback {
            func,
            user_data,
            generation: id.generation(),
        });

        id.into()
    })
}

/// Look up `id` in `app_ref.callbacks` and invoke the stored foreign
/// callback. Shared by [`mikui_app_fire_action`] (explicit, host-driven
/// firing) and the `ActionRegistry` remote-fire hook
/// [`mikui_app_run_console`] installs (#562), so a real interactive
/// dispatch through the console loop reaches the same foreign callback a
/// direct `mikui_app_fire_action` call does.
///
/// Scoped so the `callbacks` borrow is dropped before `func` runs below —
/// `func` is the host's callback, which may re-enter mikui (e.g.
/// `mikui_app_remove_node` on its own button, the delete-row pattern).
/// `func`/`user_data` are both `Copy` (a fn pointer and a raw pointer), so
/// copying them out of the borrow costs nothing.
fn invoke_foreign_callback(app_ref: &MikuiApp, id: MikuiActionId) -> MikuiResult {
    let (func, user_data) = {
        let callbacks = app_ref.callbacks.borrow();
        let Some(slot) = callbacks.get(id.index as usize) else {
            return MikuiResult::error(MikuiErrorCode::MikuiInvalidParameter, "Unknown action id");
        };
        let Some(cb) = slot else {
            return MikuiResult::error(MikuiErrorCode::MikuiInvalidParameter, "Action id is empty");
        };
        if cb.generation != id.generation {
            return MikuiResult::error(MikuiErrorCode::MikuiInvalidParameter, "Action id is stale");
        }
        (cb.func, cb.user_data)
    };
    func(user_data);
    MikuiResult::success()
}

/// Only referenced from the `console`-feature path (`build_console_core`,
/// `mikui_app_run_console`) and this crate's own tests — gated so a
/// `--no-default-features --features web` build doesn't see it as unused
/// dead code.
///
/// Install the hook that routes a live *remote* action's
/// `AppTree::fire_action` dispatch — the exact call a real interactive
/// activation makes (`mikui_console`'s `activate_selected`) — to this
/// binding's own foreign-callback table via [`invoke_foreign_callback`]
/// (#562). Must run before the tree holding the registry moves anywhere
/// (e.g. [`build_console_core`]'s `mem::replace` into the console loop) so
/// the hook travels with it.
///
/// `app` is a raw pointer rather than a borrow so the closure it installs
/// doesn't need to hold one: it stays valid as long as the caller doesn't
/// free `app` while the hook can still fire. True for `build_console_core`'s
/// caller, `mikui_app_run_console` (its blocking `console.run()` keeps `app`
/// alive by contract), and for this function's own `#[cfg(test)]` callers
/// below, which free `app` only after they're done firing through it.
///
/// ## The empty-placeholder problem (#562 follow-up)
///
/// Once the tree moves (see `build_console_core`), `app_ref.tree` no longer
/// holds the live tree the console is actually running — it holds the empty
/// `AppTree::new()` placeholder left behind by the move. A foreign callback
/// fired through this hook commonly re-enters mikui (e.g.
/// `mikui_app_remove_node` on its own button, the delete-row pattern), and
/// every one of those `mikui_app_*` entry points reads `app_ref.tree` — so
/// without help, a reentrant call during a real console session would
/// observe only the empty placeholder: `remove_node` would fail with
/// `MikuiInvalidParameter` and `snapshot_json` would show just an empty
/// root, even though the real UI the user is looking at is anything but
/// empty.
///
/// The hook gets `&mut AppTree` — the SAME storage the console keeps
/// rendering from (see `AppTree::fire_action`) — specifically so it can
/// paper over this: `mem::swap` that live tree into `app_ref.tree` for the
/// duration of the foreign callback, so every reentrant `mikui_app_*` call
/// sees and mutates the real data, then swap back so the console's own
/// tree ends up with whatever the callback changed. `app_ref.tree` is
/// empty again as soon as the hook returns — consistent with the
/// before-this-call invariant — but for the callback's own duration it is
/// the live tree.
#[cfg(feature = "console")]
fn install_remote_console_hook(app: *const MikuiApp) {
    // SAFETY: caller guarantees `app` is non-null and was produced by
    // `mikui_app_new`.
    let app_ref = unsafe { &*app };
    app_ref.tree.borrow_mut().actions_mut().set_remote_hook(
        move |live_tree: &mut AppTree, id: ActionId| {
            // SAFETY: see this function's own doc.
            let app_ref = unsafe { &*app };
            {
                std::mem::swap(&mut *app_ref.tree.borrow_mut(), live_tree);
            }
            let _ = invoke_foreign_callback(app_ref, id.into());
            {
                std::mem::swap(&mut *app_ref.tree.borrow_mut(), live_tree);
            }
        },
    );
}

/// Install the console hook and hand the tree off to a fresh
/// `mikui_core::components::Mikui`, exactly as `mikui_app_run_console` needs
/// for its blocking `console.run()` loop — split out so a test can drive
/// the SAME production sequence (hook installed, tree moved, placeholder
/// left behind) without needing a real terminal (#562 follow-up). Gated
/// like `install_remote_console_hook` above, for the same reason.
#[cfg(feature = "console")]
fn build_console_core(app: *mut MikuiApp) -> mikui_core::components::Mikui {
    // #562: a registered foreign callback has no local closure in the
    // runtime's own `ActionRegistry` (it's a `register_remote` slot — this
    // binding's own `callbacks` table is where the real function pointer
    // lives). Real interactive dispatch fires every action through
    // `AppTree::fire_action`, which silently no-ops for a remote slot
    // unless a hook is installed; install one *before* the tree below
    // moves into the console, so it travels with it and real Enter/Space
    // activation reaches `invoke_foreign_callback` the same way an
    // explicit `mikui_app_fire_action` call already does.
    install_remote_console_hook(app);
    // SAFETY: caller guarantees `app` was produced by `mikui_app_new`.
    // Shared ref only: every field is a `RefCell`, and the hook above keeps
    // its own `&MikuiApp` (#299).
    let app_ref = unsafe { &*app };
    // Move the tree out of the MikuiApp; the binding cannot be reused
    // after a successful `run_console`, mirroring the v0.4.x semantics
    // where `app.run()` consumed the Rust `Mikui`. The C host calls
    // `mikui_app_free` after run returns.
    let tree = std::mem::replace(&mut *app_ref.tree.borrow_mut(), AppTree::new());
    mikui_core::components::Mikui::with_tree(tree)
}

/// Fire a registered callback. Useful for test harnesses; the actual UI
/// fires callbacks via the renderer (console / web / wgpu) when a button
/// is pressed.
#[no_mangle]
pub unsafe extern "C" fn mikui_app_fire_action(
    app: *mut MikuiApp,
    id: MikuiActionId,
) -> MikuiResult {
    ffi_guard(panic_result(), || {
        if app.is_null() {
            return MikuiResult::error(
                MikuiErrorCode::MikuiInvalidParameter,
                "App pointer is null",
            );
        }
        // SAFETY: caller guarantees `app` was produced by `mikui_app_new`.
        let app_ref = unsafe { &*app };
        // Consult the runtime registry first (#83): `sweep_stale_callbacks`
        // clears this binding's own table on removal, but only from
        // `mikui_app_remove_node` — asking the registry directly here is
        // what actually rejects a stale id if this ever runs without that
        // sweep having happened (e.g. a future caller that frees a node
        // through a path that skips it).
        let is_live = app_ref.tree.borrow().actions().contains(id.into());
        if !is_live {
            return MikuiResult::error(
                MikuiErrorCode::MikuiInvalidParameter,
                "Action id is stale or removed",
            );
        }
        invoke_foreign_callback(app_ref, id)
    })
}

// -------------------------------------------------------------------------
// Selector-based interaction driver (#592, FFI exposure of #577)
// -------------------------------------------------------------------------

/// Map a [`ResolveError`] to `MikuiSelectorNotFound`/`MikuiSelectorAmbiguous`
/// (see [`MikuiErrorCode`]'s own doc).
fn resolve_error_code(error: &ResolveError) -> MikuiErrorCode {
    match error {
        ResolveError::NotFound => MikuiErrorCode::MikuiSelectorNotFound,
        ResolveError::Ambiguous(_) => MikuiErrorCode::MikuiSelectorAmbiguous,
    }
}

/// Map an [`InteractError`] to its specific [`MikuiErrorCode`] variant so a
/// caller can branch on the reason `mikui_app_press`/`_set_value`/
/// `_set_focus` failed without string-matching [`MikuiResult::message`].
fn interact_error_code(error: &InteractError) -> MikuiErrorCode {
    match error {
        InteractError::Resolve(e) => resolve_error_code(e),
        InteractError::WrongKind { .. } => MikuiErrorCode::MikuiWrongNodeKind,
        InteractError::Disabled => MikuiErrorCode::MikuiNodeDisabled,
        InteractError::NoAction => MikuiErrorCode::MikuiNoAction,
    }
}

/// Resolve `selector` to exactly one live node. Returns
/// `MikuiNodeId{UINT_MAX, UINT_MAX}` if it matched zero or more than one,
/// with no way to tell which from the return value alone — see
/// `mikui_app_resolve_checked` for a side-effect-free way to get the
/// specific [`MikuiErrorCode`] reason, or `mikui_app_press`/`_set_value`/
/// `_set_focus` for the equivalent *driving* operations, which also report
/// it (but, unlike this function and `_checked`, actually fire/mutate/focus
/// on success).
#[no_mangle]
pub unsafe extern "C" fn mikui_app_resolve(
    app: *const MikuiApp,
    selector: MikuiSelector,
) -> MikuiNodeId {
    ffi_guard(invalid_node(), || {
        if app.is_null() {
            return invalid_node();
        }
        // SAFETY: see `mikui_app_view_child`.
        let app_ref = unsafe { &*app };
        let owned = match unsafe { read_selector(selector) } {
            Ok(o) => o,
            // `mikui_app_resolve` returns a bare `MikuiNodeId`, never a
            // `MikuiResult` — the allocated error message has no way to
            // reach the caller, so it must be freed here or it leaks for
            // good (see `MikuiResult::discard`'s own doc).
            Err(e) => {
                e.discard();
                return invalid_node();
            }
        };
        let tree = app_ref.tree.borrow();
        match interact::resolve(&tree, owned.as_selector()) {
            Ok(id) => id.into(),
            Err(_) => invalid_node(),
        }
    })
}

/// Resolve `selector` like [`mikui_app_resolve`], but — unlike it — report
/// *why* zero or more than one node matched, without any of
/// `mikui_app_press`/`_set_value`/`_set_focus`'s side effects (no fire, no
/// mutation, no focus change): the side-effect-free way to tell
/// `MikuiSelectorNotFound` apart from `MikuiSelectorAmbiguous` (#592's own
/// issue text names shaping `ResolveError::Ambiguous`'s candidate list for
/// the C ABI as part of this driver's design question; `MikuiResult::message`
/// lists every colliding node, same as the other three operations' own
/// error text).
///
/// On success, `*out_node` is the resolved id and the return value's `code`
/// is `MikuiSuccess`. On failure, `*out_node` is set to the invalid
/// sentinel and the return value's `code` names the reason. `out_node` must
/// be a valid, non-NULL pointer to a writable `MikuiNodeId`.
#[no_mangle]
pub unsafe extern "C" fn mikui_app_resolve_checked(
    app: *const MikuiApp,
    selector: MikuiSelector,
    out_node: *mut MikuiNodeId,
) -> MikuiResult {
    ffi_guard(panic_result(), || {
        if out_node.is_null() {
            return MikuiResult::error(
                MikuiErrorCode::MikuiInvalidParameter,
                "out_node pointer is null",
            );
        }
        // SAFETY: checked non-NULL above; caller guarantees it is writable
        // for the duration of this call. Written unconditionally, before
        // any other early return below, so every failure path — including
        // ones added later — invalidates the handle by construction rather
        // than by each call site remembering to (the bug a prior review
        // caught: the `app.is_null()` branch used to return early without
        // touching `*out_node` at all, leaving a caller's reused output
        // variable at its previous, valid-looking value). Any `Ok` path
        // below overwrites this with the real resolved id.
        unsafe { *out_node = invalid_node() };

        if app.is_null() {
            return MikuiResult::error(
                MikuiErrorCode::MikuiInvalidParameter,
                "App pointer is null",
            );
        }
        // SAFETY: see `mikui_app_view_child`.
        let app_ref = unsafe { &*app };
        let owned = match unsafe { read_selector(selector) } {
            Ok(o) => o,
            Err(e) => return e,
        };
        let tree = app_ref.tree.borrow();
        match interact::resolve(&tree, owned.as_selector()) {
            Ok(id) => {
                // SAFETY: see above.
                unsafe { *out_node = id.into() };
                MikuiResult::success()
            }
            Err(e) => MikuiResult::error(resolve_error_code(&e), &e.to_string()),
        }
    })
}

/// Resolve `selector` to an enabled `Button` with a registered `on_press`
/// and fire it — the FFI-equivalent of a real click, through a selector
/// instead of the `MikuiActionId` [`mikui_app_fire_action`] already takes.
///
/// `mikui_runtime::interact::press` only fires a *locally* registered
/// action (see its own `PressOutcome` doc) — every button an FFI binding
/// builds registers through [`mikui_app_register_callback`] instead, a
/// remote slot `interact::press` alone cannot reach. This finishes that
/// dispatch through the same `invoke_foreign_callback` path
/// `mikui_app_fire_action` uses.
#[no_mangle]
pub unsafe extern "C" fn mikui_app_press(
    app: *mut MikuiApp,
    selector: MikuiSelector,
) -> MikuiResult {
    ffi_guard(panic_result(), || {
        if app.is_null() {
            return MikuiResult::error(
                MikuiErrorCode::MikuiInvalidParameter,
                "App pointer is null",
            );
        }
        // SAFETY: see `mikui_app_view_child`.
        let app_ref = unsafe { &*app };
        let owned = match unsafe { read_selector(selector) } {
            Ok(o) => o,
            Err(e) => return e,
        };
        let action = {
            // Scoped so the `tree` borrow is dropped before the foreign
            // callback runs below — see `invoke_foreign_callback`'s own
            // doc on why that matters (a reentrant call into this `app`).
            let tree = app_ref.tree.borrow();
            match interact::press(&tree, owned.as_selector()) {
                Ok(outcome) => outcome.action,
                Err(e) => return MikuiResult::error(interact_error_code(&e), &e.to_string()),
            }
        };
        invoke_foreign_callback(app_ref, action.into())
    })
}

/// Resolve `selector` to an enabled `TextField` and replace its value — the
/// FFI-equivalent of typing into it. See `mikui_runtime::interact::set_value`.
#[no_mangle]
pub unsafe extern "C" fn mikui_app_set_value(
    app: *mut MikuiApp,
    selector: MikuiSelector,
    value: *const c_char,
) -> MikuiResult {
    ffi_guard(panic_result(), || {
        if app.is_null() {
            return MikuiResult::error(
                MikuiErrorCode::MikuiInvalidParameter,
                "App pointer is null",
            );
        }
        // SAFETY: see `mikui_app_view_child`.
        let app_ref = unsafe { &*app };
        let owned = match unsafe { read_selector(selector) } {
            Ok(o) => o,
            Err(e) => return e,
        };
        let value = match unsafe { read_str(value, "value") } {
            Ok(s) => s,
            Err(e) => return e,
        };
        let mut tree = app_ref.tree.borrow_mut();
        match interact::set_value(&mut tree, owned.as_selector(), &value) {
            Ok(()) => MikuiResult::success(),
            Err(e) => MikuiResult::error(interact_error_code(&e), &e.to_string()),
        }
    })
}

/// Resolve `selector` to an enabled `TextField` and focus it — the
/// FFI-equivalent of a click/Tab landing on it. See
/// `mikui_runtime::interact::set_focus`.
#[no_mangle]
pub unsafe extern "C" fn mikui_app_set_focus(
    app: *mut MikuiApp,
    selector: MikuiSelector,
) -> MikuiResult {
    ffi_guard(panic_result(), || {
        if app.is_null() {
            return MikuiResult::error(
                MikuiErrorCode::MikuiInvalidParameter,
                "App pointer is null",
            );
        }
        // SAFETY: see `mikui_app_view_child`.
        let app_ref = unsafe { &*app };
        let owned = match unsafe { read_selector(selector) } {
            Ok(o) => o,
            Err(e) => return e,
        };
        let mut tree = app_ref.tree.borrow_mut();
        match interact::set_focus(&mut tree, owned.as_selector()) {
            Ok(()) => MikuiResult::success(),
            Err(e) => MikuiResult::error(interact_error_code(&e), &e.to_string()),
        }
    })
}

// -------------------------------------------------------------------------
// States — a pointer of the host's and the function that frees it
// -------------------------------------------------------------------------

/// Names one state of one application. A `generation` of 0 is never live.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct MikuiStateId {
    /// Which application the state belongs to.
    pub application: u64,
    /// The state's place in it.
    pub index: u32,
    /// Which use of that place this is.
    pub generation: u32,
}

impl From<StateId> for MikuiStateId {
    fn from(id: StateId) -> Self {
        Self {
            application: id.application(),
            index: id.index(),
            generation: id.generation(),
        }
    }
}

impl From<MikuiStateId> for StateId {
    fn from(id: MikuiStateId) -> Self {
        StateId::new(id.application, id.index, id.generation)
    }
}

fn invalid_state() -> MikuiStateId {
    MikuiStateId {
        application: 0,
        index: 0,
        generation: 0,
    }
}

/// The host's object. `release` is set once the application has taken it, so a
/// refused one stays the host's.
struct ForeignValue {
    data: *mut c_void,
    release: Cell<Option<extern "C" fn(*mut c_void)>>,
}

impl ForeignValue {
    fn new(data: *mut c_void) -> Rc<Self> {
        Rc::new(Self {
            data,
            release: Cell::new(None),
        })
    }
}

impl Drop for ForeignValue {
    fn drop(&mut self) {
        if let Some(release) = self.release.get() {
            release(self.data);
        }
    }
}

/// Keep `data` as a state of the application. mikui calls `release(data)`
/// once, when the state gets another value or the application is freed;
/// `release` may be NULL.
///
/// On failure the returned id has `generation` 0, and the caller keeps `data`.
///
/// `release` runs with no borrow of the application held. It may call any
/// `mikui_app_*` function on the same application except `mikui_app_free`.
/// While the application is being freed, all its states are already closed,
/// and the state functions of another application fail.
#[no_mangle]
pub unsafe extern "C" fn mikui_app_state_new(
    app: *mut MikuiApp,
    data: *mut c_void,
    release: Option<extern "C" fn(*mut c_void)>,
) -> MikuiStateId {
    ffi_guard(invalid_state(), || {
        if app.is_null() {
            return invalid_state();
        }
        // SAFETY: see `mikui_app_view_child`.
        let app_ref = unsafe { &*app };
        let value = ForeignValue::new(data);
        let kept: Rc<dyn Any> = value.clone();
        match app_ref.engine.insert(app_ref.engine.scope(), kept) {
            Ok(id) => {
                value.release.set(release);
                id.into()
            }
            Err(_) => invalid_state(),
        }
    })
}

/// The pointer a state holds. NULL when `id` is not live or names another
/// application, so a state that holds NULL reads the same.
#[no_mangle]
pub unsafe extern "C" fn mikui_app_state_get(
    app: *const MikuiApp,
    id: MikuiStateId,
) -> *mut c_void {
    ffi_guard(ptr::null_mut(), || {
        if app.is_null() {
            return ptr::null_mut();
        }
        // SAFETY: see `mikui_app_root`.
        let app_ref = unsafe { &*app };
        let value = app_ref.engine.get(id.into()).ok();
        value
            .and_then(|value| value.downcast_ref::<ForeignValue>().map(|value| value.data))
            .unwrap_or(ptr::null_mut())
    })
}

/// Put `data` in a live state. The old value's `release` is called once, after
/// the new one is in place; see [`mikui_app_state_new`] for what it may call.
///
/// On an error, also for an id of another application, the caller keeps `data`.
#[no_mangle]
pub unsafe extern "C" fn mikui_app_state_set(
    app: *mut MikuiApp,
    id: MikuiStateId,
    data: *mut c_void,
    release: Option<extern "C" fn(*mut c_void)>,
) -> MikuiResult {
    ffi_guard(panic_result(), || {
        if app.is_null() {
            return MikuiResult::error(
                MikuiErrorCode::MikuiInvalidParameter,
                "App pointer is null",
            );
        }
        // SAFETY: see `mikui_app_view_child`.
        let app_ref = unsafe { &*app };
        let value = ForeignValue::new(data);
        let kept: Rc<dyn Any> = value.clone();
        match app_ref.engine.replace(id.into(), kept) {
            Ok(old) => {
                value.release.set(release);
                drop(value);
                // Last: the old value's `release` may change the state again.
                drop(old);
                MikuiResult::success()
            }
            Err(error) => {
                MikuiResult::error(MikuiErrorCode::MikuiInvalidParameter, &error.to_string())
            }
        }
    })
}

// -------------------------------------------------------------------------
// Renderer entry — console
// -------------------------------------------------------------------------

/// Run the application via the real console backend. Hands the runtime
/// `AppTree` to `mikui_console::Mikui::from_core` and invokes its interactive
/// loop. The Codex round-8 regression (Sprint 4 round-7 shipped a stub
/// `println!` summary instead of the real backend) is corrected here.
///
/// Requires the `console` feature (default). Without it, returns
/// `MikuiErrorCode::MikuiRuntimeError`.
///
/// Single function (not cfg-gated declaration) so cbindgen emits one
/// prototype regardless of build features — duplicate prototypes are
/// invalid C and the header would fail to compile downstream.
#[no_mangle]
pub unsafe extern "C" fn mikui_app_run_console(app: *mut MikuiApp) -> MikuiResult {
    ffi_guard(panic_result(), || {
        if app.is_null() {
            return MikuiResult::error(
                MikuiErrorCode::MikuiInvalidParameter,
                "App pointer is null",
            );
        }
        #[cfg(feature = "console")]
        {
            let core = build_console_core(app);
            let console = match mikui_console::Mikui::from_core(core) {
                Ok(m) => m,
                Err(e) => {
                    return MikuiResult::error(
                        MikuiErrorCode::MikuiInitializationFailed,
                        &e.to_string(),
                    );
                }
            };
            match console.run() {
                Ok(()) => MikuiResult::success(),
                Err(e) => MikuiResult::error(MikuiErrorCode::MikuiRuntimeError, &e.to_string()),
            }
        }
        #[cfg(not(feature = "console"))]
        {
            let _ = app;
            MikuiResult::error(
                MikuiErrorCode::MikuiRuntimeError,
                "mikui-c was built without the `console` feature",
            )
        }
    })
}

// -------------------------------------------------------------------------
// Snapshot — parity-test entry point
// -------------------------------------------------------------------------

/// Emit a canonical JSON snapshot of the current tree. Used by the
/// cross-binding parity tests; the host frees the returned buffer via
/// [`mikui_free_error_message`] (same allocator).
#[no_mangle]
pub unsafe extern "C" fn mikui_app_snapshot_json(app: *const MikuiApp) -> *mut c_char {
    ffi_guard(ptr::null_mut(), || {
        if app.is_null() {
            return ptr::null_mut();
        }
        // SAFETY: caller guarantees `app` was produced by `mikui_app_new`.
        let app_ref = unsafe { &*app };
        let tree = app_ref.tree.borrow();
        let snapshot = mikui_runtime::snapshot::TreeSnapshot::of(&tree);
        let json = snapshot.to_json();
        CString::new(json)
            .map(|cs| cs.into_raw())
            .unwrap_or(ptr::null_mut())
    })
}

/// Free an error message or JSON buffer returned by mikui functions.
#[no_mangle]
pub unsafe extern "C" fn mikui_free_error_message(message: *mut c_char) {
    ffi_guard((), || {
        if message.is_null() {
            return;
        }
        // SAFETY: caller guarantees `message` was returned by an mikui function
        // (via `CString::into_raw`). Reconstructing the CString drops it.
        unsafe {
            let _ = CString::from_raw(message);
        }
    })
}

/// Get version information.
#[no_mangle]
pub extern "C" fn mikui_version() -> *const c_char {
    ffi_guard(ptr::null(), || {
        static VERSION: &str = concat!(env!("CARGO_PKG_VERSION"), "\0");
        VERSION.as_ptr() as *const c_char
    })
}

// Button variant constants for C.
#[no_mangle]
pub static MIKUI_BUTTON_PRIMARY: c_int = 0;
#[no_mangle]
pub static MIKUI_BUTTON_SECONDARY: c_int = 1;
#[no_mangle]
pub static MIKUI_BUTTON_DESTRUCTIVE: c_int = 2;
#[no_mangle]
pub static MIKUI_BUTTON_OUTLINE: c_int = 3;
#[no_mangle]
pub static MIKUI_BUTTON_GHOST: c_int = 4;
#[no_mangle]
pub static MIKUI_BUTTON_LINK: c_int = 5;

// Text variant constants for C.
#[no_mangle]
pub static MIKUI_TEXT_BODY: c_int = 0;
#[no_mangle]
pub static MIKUI_TEXT_HEADING_1: c_int = 1;
#[no_mangle]
pub static MIKUI_TEXT_HEADING_2: c_int = 2;
#[no_mangle]
pub static MIKUI_TEXT_HEADING_3: c_int = 3;
#[no_mangle]
pub static MIKUI_TEXT_CAPTION: c_int = 4;
#[no_mangle]
pub static MIKUI_TEXT_LABEL: c_int = 5;
#[no_mangle]
pub static MIKUI_TEXT_CODE: c_int = 6;
#[no_mangle]
pub static MIKUI_TEXT_HEADING_4: c_int = 7;

// Image fit constants for C.
#[no_mangle]
pub static MIKUI_IMAGE_FIT_CONTAIN: c_int = 0;
#[no_mangle]
pub static MIKUI_IMAGE_FIT_COVER: c_int = 1;

#[cfg(test)]
mod tests {
    use super::*;
    use std::ffi::CString;

    #[test]
    fn the_thread_that_makes_an_app_keeps_no_reference_to_its_engine() {
        let app = mikui_app_new();
        // SAFETY: `app` is live until it is freed here, once.
        unsafe {
            // A handle looks its engine up in the thread's registry.
            assert!((*app).engine.scope().is_closed());
            mikui_app_free(app);
        }
    }

    #[test]
    fn build_a_tree_through_the_handle_api() {
        // SAFETY: every FFI call in this test runs on the same thread and
        // every pointer comes from a `Box::into_raw` we own.
        unsafe {
            let app = mikui_app_new();
            assert!(!app.is_null());

            let root = mikui_app_root(app);
            let class = CString::new("flex").unwrap();
            let view = mikui_app_view_child(app, root, class.as_ptr());
            assert_ne!(view, invalid_node());

            let content = CString::new("hello").unwrap();
            let empty = CString::new("").unwrap();
            let text = mikui_app_text_child(
                app,
                view,
                content.as_ptr(),
                MIKUI_TEXT_HEADING_1,
                empty.as_ptr(),
            );
            assert_ne!(text, invalid_node());

            let label = CString::new("ok").unwrap();
            let button = mikui_app_button_child(
                app,
                view,
                label.as_ptr(),
                MIKUI_BUTTON_PRIMARY,
                empty.as_ptr(),
                invalid_action(),
            );
            assert_ne!(button, invalid_node());

            // Snapshot the tree and confirm it contains the labels.
            let json_ptr = mikui_app_snapshot_json(app);
            assert!(!json_ptr.is_null());
            let json = CStr::from_ptr(json_ptr).to_str().unwrap();
            assert!(json.contains("hello"));
            assert!(json.contains("\"label\":\"ok\""));
            mikui_free_error_message(json_ptr);

            mikui_app_free(app);
        }
    }

    #[test]
    fn handle_callback_round_trip() {
        // SAFETY: as above — single-threaded test, every pointer owned here.
        unsafe {
            extern "C" fn cb(data: *mut c_void) {
                // `data` is `&Cell<u32>` cast to `*mut c_void`.
                // SAFETY: the test owns the Cell on the stack and passes
                // its address as `user_data`; the callback runs before the
                // Cell goes out of scope.
                let cell = data as *const std::cell::Cell<u32>;
                let c = unsafe { &*cell };
                c.set(c.get() + 1);
            }

            let counter = std::cell::Cell::new(0u32);
            let app = mikui_app_new();
            let id =
                mikui_app_register_callback(app, Some(cb), (&counter) as *const _ as *mut c_void);
            assert_ne!(id, invalid_action());
            let result = mikui_app_fire_action(app, id);
            assert!(matches!(result.code, MikuiErrorCode::MikuiSuccess));
            assert_eq!(counter.get(), 1);

            mikui_app_free(app);
        }
    }

    #[test]
    #[cfg(feature = "console")]
    fn remote_console_hook_routes_fire_action_to_the_foreign_callback() {
        // #562 regression: a registered foreign callback must fire through
        // `AppTree::fire_action` — the exact dispatch a real interactive
        // activation uses (`mikui_console::Mikui::activate_selected`'s
        // `self.core.tree_mut().fire_action(action_id)`), not only through
        // the `mikui_app_fire_action` test-harness bypass
        // `handle_callback_round_trip` above exercises.
        // `build_console_core` is the exact helper `mikui_app_run_console`
        // calls to install the hook and hand the tree to the console loop;
        // this test calls it directly and then fires through the moved
        // tree's own `fire_action` — zero console/terminal involved,
        // matching this codebase's own pattern for testing one layer below
        // a blocking interactive loop (see
        // `mikui_console::high_level::tests::
        // menu_list_input_moves_the_rendered_highlight_and_confirms`).
        //
        // Before this fix, `ActionRegistry::fire` silently no-opped for a
        // remote (FFI-registered) action id — the foreign callback only
        // ever ran via the `mikui_app_fire_action` bypass, never through
        // real Enter/Space console dispatch.
        unsafe {
            extern "C" fn cb(data: *mut c_void) {
                let cell = data as *const std::cell::Cell<u32>;
                let c = unsafe { &*cell };
                c.set(c.get() + 1);
            }

            let counter = std::cell::Cell::new(0u32);
            let app = mikui_app_new();
            let root = mikui_app_root(app);
            let action =
                mikui_app_register_callback(app, Some(cb), (&counter) as *const _ as *mut c_void);
            let class = CString::new("").unwrap();
            let label = CString::new("ok").unwrap();
            let button = mikui_app_button_child(
                app,
                root,
                label.as_ptr(),
                MIKUI_BUTTON_PRIMARY,
                class.as_ptr(),
                action,
            );
            assert_ne!(button, invalid_node());

            let mut core = build_console_core(app);

            let ctx = core.tree_mut().fire_action(action.into());
            assert!(
                !ctx.is_dirty(),
                "a remote hook has no RuntimeCtx to populate"
            );
            assert_eq!(
                counter.get(),
                1,
                "fire_action must route a live remote action to the \
                 installed hook, which must in turn invoke the foreign \
                 callback"
            );

            mikui_app_free(app);
        }
    }

    #[test]
    fn a_callback_can_reentrantly_construct_nodes_and_register_another_callback() {
        // Review on #585 round 4: `mikui_app_view_child`/`_text_child`/
        // `_button_child_with_disabled`/`_register_callback` each used to
        // build a bare `&mut MikuiApp` from `app`. `mikui_app_fire_action`
        // (and the console hook, #562 follow-up above) already holds a
        // `&MikuiApp` across the foreign callback it invokes — a reentrant
        // call into any of those four from inside that callback therefore
        // created a second, mutable reference to the SAME `MikuiApp` while
        // the first, shared one was still live on the stack. `cargo
        // +nightly miri test` (both Stacked Borrows and Tree Borrows) does
        // not flag this specific pattern — every `MikuiApp` field is a
        // `RefCell`, so every actual access goes through `UnsafeCell`,
        // which both aliasing models exempt — but relying on that
        // exemption at the OUTER, whole-struct reference type is fragile:
        // it silently stops holding the moment a future field stops being
        // a `RefCell`, or a future line reads/writes `*app_ref` directly.
        // Fixed by switching all four to `&MikuiApp` — nothing in any of
        // them ever needed exclusive access — matching the precedent
        // `mikui_app_remove_node` already set for the reentrant-removal
        // case this test's sibling above covers.
        unsafe {
            // Results are recorded here rather than asserted on inside the
            // `extern "C"` callbacks below — a panic cannot unwind out of
            // an `extern "C" fn` boundary; it aborts the whole test binary
            // rather than reporting a clean test failure. Asserting after
            // `fire_action` returns, on these cells, is the same pattern
            // `removal_code` uses in the sibling test above.
            struct Observed {
                app: *mut MikuiApp,
                parent: MikuiNodeId,
                view: std::cell::Cell<MikuiNodeId>,
                text: std::cell::Cell<MikuiNodeId>,
                nested_action: std::cell::Cell<MikuiActionId>,
                nested_button: std::cell::Cell<MikuiNodeId>,
                nested_fire_code: std::cell::Cell<Option<MikuiErrorCode>>,
                nested_fired: std::cell::Cell<bool>,
            }

            extern "C" fn nested_cb(data: *mut c_void) {
                let obs = unsafe { &*(data as *const Observed) };
                obs.nested_fired.set(true);
            }

            extern "C" fn outer_cb(data: *mut c_void) {
                let obs = unsafe { &*(data as *const Observed) };

                // Reentrant construction on the SAME `app` pointer this
                // callback's own caller still holds a live `&MikuiApp` for.
                let class = CString::new("").unwrap();
                let view = unsafe { mikui_app_view_child(obs.app, obs.parent, class.as_ptr()) };
                obs.view.set(view);

                let text_content = CString::new("built reentrantly").unwrap();
                let text = unsafe {
                    mikui_app_text_child(obs.app, view, text_content.as_ptr(), 0, class.as_ptr())
                };
                obs.text.set(text);

                // Reentrant registration, then firing the newly-registered
                // action — also reentrant, through `mikui_app_fire_action`.
                let nested_action =
                    unsafe { mikui_app_register_callback(obs.app, Some(nested_cb), data) };
                obs.nested_action.set(nested_action);
                let label = CString::new("nested").unwrap();
                let nested_button = unsafe {
                    mikui_app_button_child(
                        obs.app,
                        view,
                        label.as_ptr(),
                        MIKUI_BUTTON_PRIMARY,
                        class.as_ptr(),
                        nested_action,
                    )
                };
                obs.nested_button.set(nested_button);
                let fire_result = unsafe { mikui_app_fire_action(obs.app, nested_action) };
                obs.nested_fire_code.set(Some(fire_result.code));
            }

            let app = mikui_app_new();
            let root = mikui_app_root(app);
            let observed = Observed {
                app,
                parent: root,
                view: std::cell::Cell::new(invalid_node()),
                text: std::cell::Cell::new(invalid_node()),
                nested_action: std::cell::Cell::new(invalid_action()),
                nested_button: std::cell::Cell::new(invalid_node()),
                nested_fire_code: std::cell::Cell::new(None),
                nested_fired: std::cell::Cell::new(false),
            };
            let outer_action = mikui_app_register_callback(
                app,
                Some(outer_cb),
                &observed as *const Observed as *mut c_void,
            );
            assert_ne!(outer_action, invalid_action());

            let result = mikui_app_fire_action(app, outer_action);
            assert!(matches!(result.code, MikuiErrorCode::MikuiSuccess));

            assert_ne!(observed.view.get(), invalid_node());
            assert_ne!(observed.text.get(), invalid_node());
            assert_ne!(observed.nested_action.get(), invalid_action());
            assert_ne!(observed.nested_button.get(), invalid_node());
            assert!(matches!(
                observed.nested_fire_code.get(),
                Some(MikuiErrorCode::MikuiSuccess)
            ));
            assert!(
                observed.nested_fired.get(),
                "the reentrantly-registered callback must itself have fired"
            );

            let json_ptr = mikui_app_snapshot_json(app);
            assert!(!json_ptr.is_null());
            let json = CStr::from_ptr(json_ptr).to_str().unwrap().to_string();
            assert!(json.contains("built reentrantly"));
            assert!(json.contains("\"label\":\"nested\""));
            mikui_free_error_message(json_ptr);

            mikui_app_free(app);
        }
    }

    #[test]
    #[cfg(feature = "console")]
    fn remote_console_hook_gives_a_reentrant_callback_the_live_tree_not_the_empty_placeholder() {
        // #562 follow-up: reproduced through the real console loop —
        // pressing Enter on a button whose callback removed itself
        // returned `MIKUI_INVALID_PARAMETER`, and the callback's own
        // snapshot showed only an empty root. `build_console_core` is the
        // exact sequence `mikui_app_run_console` runs before its blocking
        // `console.run()` — install the hook, then move the real tree out
        // of `app_ref.tree`, leaving the empty `AppTree::new()` placeholder
        // behind. This test drives that SAME sequence (not a copy of its
        // steps) and fires AFTER the move, through the moved tree's own
        // `fire_action` — exactly what `activate_selected` does on a real
        // Enter/Space — to prove a reentrant `mikui_app_*` call from
        // inside the callback sees live data, not the placeholder.
        unsafe {
            struct Observed {
                app: *mut MikuiApp,
                button: std::cell::Cell<MikuiNodeId>,
                saw_live_snapshot: std::cell::Cell<bool>,
                removal_code: std::cell::Cell<Option<MikuiErrorCode>>,
                // A panic cannot unwind out of an `extern "C" fn` — it
                // aborts the whole test binary rather than reporting a
                // clean test failure — so reentrant-construction results
                // are recorded here and asserted after `fire_action`
                // returns, same as `removal_code` above.
                nested_view: std::cell::Cell<MikuiNodeId>,
                nested_text: std::cell::Cell<MikuiNodeId>,
                nested_action: std::cell::Cell<MikuiActionId>,
            }

            extern "C" fn cb(data: *mut c_void) {
                // SAFETY: the test owns `Observed` on the stack and passes
                // its address as `user_data`; the callback runs before it
                // goes out of scope.
                let obs = unsafe { &*(data as *const Observed) };

                // A reentrant snapshot — must show the real button, not an
                // empty root.
                let json_ptr = unsafe { mikui_app_snapshot_json(obs.app) };
                assert!(!json_ptr.is_null());
                // SAFETY: `mikui_app_snapshot_json` returns a valid
                // NUL-terminated buffer on success, freed below.
                let json = unsafe { CStr::from_ptr(json_ptr) }
                    .to_str()
                    .unwrap()
                    .to_string();
                obs.saw_live_snapshot
                    .set(json.contains("\"label\":\"delete me\""));
                unsafe { mikui_free_error_message(json_ptr) };

                // Reentrant construction and registration — review on #585
                // round 4: the hook (this call's own caller) holds a
                // `&MikuiApp` across this very callback and uses it again
                // below (the swap-back); `view_child`/`text_child`/
                // `button_child`/`register_callback` each used to build a
                // `&mut MikuiApp` from the same `app` pointer, aliasing
                // that still-live shared reference. See the sibling test
                // above for why that's fixed anyway even though Miri
                // doesn't flag this exact trace.
                let class = CString::new("").unwrap();
                let view =
                    unsafe { mikui_app_view_child(obs.app, obs.button.get(), class.as_ptr()) };
                obs.nested_view.set(view);
                let text_content = CString::new("built reentrantly").unwrap();
                let text = unsafe {
                    mikui_app_text_child(obs.app, view, text_content.as_ptr(), 0, class.as_ptr())
                };
                obs.nested_text.set(text);
                let nested_action = unsafe { mikui_app_register_callback(obs.app, Some(cb), data) };
                obs.nested_action.set(nested_action);

                // A reentrant removal of the callback's own button — must
                // succeed against the live tree.
                let result = unsafe { mikui_app_remove_node(obs.app, obs.button.get()) };
                obs.removal_code.set(Some(result.code));
            }

            let app = mikui_app_new();
            let root = mikui_app_root(app);
            let class = CString::new("").unwrap();
            let label = CString::new("delete me").unwrap();

            let observed = Observed {
                app,
                button: std::cell::Cell::new(invalid_node()),
                saw_live_snapshot: std::cell::Cell::new(false),
                removal_code: std::cell::Cell::new(None),
                nested_view: std::cell::Cell::new(invalid_node()),
                nested_text: std::cell::Cell::new(invalid_node()),
                nested_action: std::cell::Cell::new(invalid_action()),
            };
            let action = mikui_app_register_callback(
                app,
                Some(cb),
                &observed as *const Observed as *mut c_void,
            );
            let button = mikui_app_button_child(
                app,
                root,
                label.as_ptr(),
                MIKUI_BUTTON_PRIMARY,
                class.as_ptr(),
                action,
            );
            assert_ne!(button, invalid_node());
            observed.button.set(button);

            // Mirrors exactly what `mikui_app_run_console` does before its
            // blocking `console.run()`: install the hook, then move the
            // real tree out of `app_ref.tree`, leaving the empty
            // placeholder behind — the state a callback sees throughout a
            // real console session.
            let mut core = build_console_core(app);

            // The console's own dispatch: fire through the MOVED tree's
            // `fire_action`, exactly like `activate_selected`, while
            // `app_ref.tree` is the empty placeholder.
            core.tree_mut().fire_action(action.into());

            assert!(
                observed.saw_live_snapshot.get(),
                "the callback's own snapshot must see the live tree, not \
                 an empty placeholder"
            );
            assert_ne!(
                observed.nested_view.get(),
                invalid_node(),
                "a reentrant view_child from inside the callback must succeed"
            );
            assert_ne!(
                observed.nested_text.get(),
                invalid_node(),
                "a reentrant text_child from inside the callback must succeed"
            );
            assert_ne!(
                observed.nested_action.get(),
                invalid_action(),
                "a reentrant register_callback from inside the callback must succeed"
            );
            assert!(
                matches!(
                    observed.removal_code.get(),
                    Some(MikuiErrorCode::MikuiSuccess)
                ),
                "a reentrant remove_node from inside the callback must \
                 succeed against the live tree, not fail with \
                 MikuiInvalidParameter against an empty placeholder"
            );

            // And the moved tree — what the console keeps rendering from —
            // must reflect the removal afterward.
            assert!(
                core.tree().get(button.into()).is_none(),
                "the removal must have landed on the SAME tree the \
                 console continues to render from"
            );

            mikui_app_free(app);
        }
    }

    #[test]
    fn unknown_class_string_still_creates_a_valid_node() {
        // #269: an unrecognized utility class no longer fails the parse —
        // it's dropped (and logged) rather than rejecting the whole node.
        // SAFETY: single-threaded test.
        unsafe {
            let app = mikui_app_new();
            let root = mikui_app_root(app);
            let bogus = CString::new("not-a-utility").unwrap();
            let id = mikui_app_view_child(app, root, bogus.as_ptr());
            assert_ne!(
                id,
                invalid_node(),
                "an unknown utility must not block node creation"
            );
            mikui_app_free(app);
        }
    }

    /// 2x1 RGBA PNG, hand-assembled (no `png` crate dependency in this
    /// crate's test-only code) so a real decode exercises `sniff_format` +
    /// `decode_rgba8` end to end rather than skipping straight to the
    /// known-good width/height.
    const TINY_PNG: &[u8] = &[
        0x89, 0x50, 0x4E, 0x47, 0x0D, 0x0A, 0x1A, 0x0A, 0x00, 0x00, 0x00, 0x0D, 0x49, 0x48, 0x44,
        0x52, 0x00, 0x00, 0x00, 0x02, 0x00, 0x00, 0x00, 0x01, 0x08, 0x06, 0x00, 0x00, 0x00, 0xF4,
        0x22, 0x7F, 0x8A, 0x00, 0x00, 0x00, 0x0E, 0x49, 0x44, 0x41, 0x54, 0x78, 0xDA, 0x63, 0xE0,
        0x12, 0x91, 0xFB, 0x0F, 0xC2, 0x00, 0x08, 0x33, 0x02, 0x77, 0x54, 0x4A, 0xF2, 0x74, 0x00,
        0x00, 0x00, 0x00, 0x49, 0x45, 0x4E, 0x44, 0xAE, 0x42, 0x60, 0x82,
    ];

    #[test]
    fn image_child_from_bytes_builds_a_node_with_decoded_dimensions() {
        // SAFETY: single-threaded test; every pointer outlives the call.
        unsafe {
            let app = mikui_app_new();
            let root = mikui_app_root(app);
            let class = CString::new("rounded-lg").unwrap();
            let id = mikui_app_image_child_from_bytes(
                app,
                root,
                TINY_PNG.as_ptr(),
                TINY_PNG.len(),
                MIKUI_IMAGE_FIT_COVER,
                class.as_ptr(),
            );
            assert_ne!(id, invalid_node());

            let json_ptr = mikui_app_snapshot_json(app);
            let json = CStr::from_ptr(json_ptr).to_str().unwrap();
            assert!(json.contains("\"width\":2"));
            assert!(json.contains("\"height\":1"));
            assert!(json.contains("\"fit\":\"cover\""));
            mikui_free_error_message(json_ptr);

            mikui_app_free(app);
        }
    }

    #[test]
    fn image_child_from_bytes_rejects_undecodable_bytes() {
        // SAFETY: single-threaded test.
        unsafe {
            let app = mikui_app_new();
            let root = mikui_app_root(app);
            let class = CString::new("").unwrap();
            let garbage = b"not an image";
            let id = mikui_app_image_child_from_bytes(
                app,
                root,
                garbage.as_ptr(),
                garbage.len(),
                MIKUI_IMAGE_FIT_CONTAIN,
                class.as_ptr(),
            );
            assert_eq!(id, invalid_node());
            mikui_app_free(app);
        }
    }

    #[test]
    fn image_child_from_bytes_rejects_null_bytes_pointer_and_unknown_fit_code() {
        // SAFETY: single-threaded test.
        unsafe {
            let app = mikui_app_new();
            let root = mikui_app_root(app);
            let class = CString::new("").unwrap();

            let null_bytes = mikui_app_image_child_from_bytes(
                app,
                root,
                ptr::null(),
                0,
                MIKUI_IMAGE_FIT_CONTAIN,
                class.as_ptr(),
            );
            assert_eq!(null_bytes, invalid_node());

            let bad_fit = mikui_app_image_child_from_bytes(
                app,
                root,
                TINY_PNG.as_ptr(),
                TINY_PNG.len(),
                99,
                class.as_ptr(),
            );
            assert_eq!(bad_fit, invalid_node());

            mikui_app_free(app);
        }
    }

    #[test]
    fn image_child_from_texture_builds_a_node_with_the_given_handle_and_size() {
        // SAFETY: single-threaded test.
        unsafe {
            let app = mikui_app_new();
            let root = mikui_app_root(app);
            let class = CString::new("").unwrap();
            let id = mikui_app_image_child_from_texture(
                app,
                root,
                42,
                64,
                32,
                MIKUI_IMAGE_FIT_CONTAIN,
                class.as_ptr(),
            );
            assert_ne!(id, invalid_node());

            let json_ptr = mikui_app_snapshot_json(app);
            let json = CStr::from_ptr(json_ptr).to_str().unwrap();
            assert!(json.contains("\"width\":64"));
            assert!(json.contains("\"height\":32"));
            mikui_free_error_message(json_ptr);

            mikui_app_free(app);
        }
    }

    #[test]
    fn image_child_from_texture_rejects_unknown_fit_code() {
        // SAFETY: single-threaded test.
        unsafe {
            let app = mikui_app_new();
            let root = mikui_app_root(app);
            let class = CString::new("").unwrap();
            let id = mikui_app_image_child_from_texture(app, root, 1, 1, 1, 99, class.as_ptr());
            assert_eq!(id, invalid_node());
            mikui_app_free(app);
        }
    }

    #[test]
    fn a_delete_row_callback_can_remove_its_own_button() {
        // The headline use case for removal: a row's own delete button
        // calls `mikui_app_remove_node` on itself from inside the callback
        // `mikui_app_fire_action` is still in the middle of invoking.
        // `fire_action` must drop its `callbacks` borrow before calling
        // the host function, or this reentrant `remove_node` (which
        // sweeps the same `callbacks` table) hits an already-borrowed
        // `RefCell` and panics — caught by `ffi_guard`, but surfacing as
        // a spurious `MikuiRuntimeError` for a removal that actually
        // happened underneath it.
        // `button`/`removal_code` are `Cell`s (not plain fields written
        // through `&mut ctx`) so every access — including the one from
        // `on_delete`, running through the raw pointer handed to
        // `mikui_app_register_callback` — goes through shared-reference
        // interior mutability. A later ordinary write through `&mut ctx`
        // would invalidate that earlier-constructed `*const DeleteCtx`,
        // same pattern as `handle_callback_round_trip`'s `Cell<u32>`.
        struct DeleteCtx {
            app: *mut MikuiApp,
            button: std::cell::Cell<MikuiNodeId>,
            removal_code: std::cell::Cell<Option<MikuiErrorCode>>,
        }

        extern "C" fn on_delete(data: *mut c_void) {
            // SAFETY: `data` is `&DeleteCtx` on the test's stack, alive for
            // the whole call (the test waits for `mikui_app_fire_action` to
            // return before it does anything else).
            let ctx = unsafe { &*(data as *const DeleteCtx) };
            // SAFETY: `ctx.app` is the same live `MikuiApp` the outer
            // `mikui_app_fire_action` call is already operating on.
            let result = unsafe { mikui_app_remove_node(ctx.app, ctx.button.get()) };
            ctx.removal_code.set(Some(result.code));
        }

        // SAFETY: single-threaded test; every pointer comes from a
        // `Box::into_raw` we own or a `CString` that outlives the call.
        unsafe {
            let app = mikui_app_new();
            let root = mikui_app_root(app);
            let class = CString::new("").unwrap();
            let label = CString::new("delete").unwrap();

            let ctx = DeleteCtx {
                app,
                button: std::cell::Cell::new(invalid_node()),
                removal_code: std::cell::Cell::new(None),
            };
            let action = mikui_app_register_callback(
                app,
                Some(on_delete),
                &ctx as *const DeleteCtx as *mut c_void,
            );
            let button = mikui_app_button_child(
                app,
                root,
                label.as_ptr(),
                MIKUI_BUTTON_PRIMARY,
                class.as_ptr(),
                action,
            );
            ctx.button.set(button);

            let fire = mikui_app_fire_action(app, action);
            assert!(
                matches!(fire.code, MikuiErrorCode::MikuiSuccess),
                "the outer fire must still report success, not a RefCell panic \
                 caught as MikuiRuntimeError: {:?}",
                fire.code
            );
            assert!(
                matches!(ctx.removal_code.get(), Some(MikuiErrorCode::MikuiSuccess)),
                "the reentrant remove_node (inside the callback) must itself \
                 succeed: {:?}",
                ctx.removal_code.get()
            );
            assert!(
                matches!(
                    mikui_app_remove_node(app, button).code,
                    MikuiErrorCode::MikuiInvalidParameter
                ),
                "the button must actually be gone after the reentrant removal"
            );

            mikui_app_free(app);
        }
    }

    #[test]
    fn remove_node_detaches_the_node_and_rejects_the_stale_id_afterward() {
        // SAFETY: single-threaded test; every pointer comes from a
        // `Box::into_raw` we own.
        unsafe {
            let app = mikui_app_new();
            let root = mikui_app_root(app);
            let class = CString::new("").unwrap();
            let view = mikui_app_view_child(app, root, class.as_ptr());
            assert_ne!(view, invalid_node());

            let result = mikui_app_remove_node(app, view);
            assert!(matches!(result.code, MikuiErrorCode::MikuiSuccess));

            // Removing the same (now-stale) id again must fail, not panic.
            let second = mikui_app_remove_node(app, view);
            assert!(matches!(second.code, MikuiErrorCode::MikuiInvalidParameter));

            mikui_app_free(app);
        }
    }

    #[test]
    fn removing_a_buttons_node_stops_its_action_from_firing() {
        // Firing an id whose button was removed must be rejected, not
        // re-invoke the (possibly use-after-free) callback — the whole
        // point of the runtime registry's generation bump on remove.
        unsafe {
            extern "C" fn cb(data: *mut c_void) {
                let cell = data as *const std::cell::Cell<u32>;
                let c = unsafe { &*cell };
                c.set(c.get() + 1);
            }

            let counter = std::cell::Cell::new(0u32);
            let app = mikui_app_new();
            let root = mikui_app_root(app);
            let action =
                mikui_app_register_callback(app, Some(cb), (&counter) as *const _ as *mut c_void);
            let class = CString::new("").unwrap();
            let label = CString::new("ok").unwrap();
            let button = mikui_app_button_child(
                app,
                root,
                label.as_ptr(),
                MIKUI_BUTTON_PRIMARY,
                class.as_ptr(),
                action,
            );
            assert_ne!(button, invalid_node());

            let removal = mikui_app_remove_node(app, button);
            assert!(matches!(removal.code, MikuiErrorCode::MikuiSuccess));

            let fire = mikui_app_fire_action(app, action);
            assert!(
                matches!(fire.code, MikuiErrorCode::MikuiInvalidParameter),
                "firing a removed button's action must be rejected"
            );
            assert_eq!(
                counter.get(),
                0,
                "the callback must not run after its node was removed"
            );

            mikui_app_free(app);
        }
    }

    #[test]
    fn remove_node_on_stale_or_root_id_returns_invalid_parameter() {
        // SAFETY: single-threaded test.
        unsafe {
            let app = mikui_app_new();
            let stale = MikuiNodeId {
                index: u32::MAX - 1,
                generation: 0,
            };
            let result = mikui_app_remove_node(app, stale);
            assert!(matches!(result.code, MikuiErrorCode::MikuiInvalidParameter));

            let root = mikui_app_root(app);
            let root_removal = mikui_app_remove_node(app, root);
            assert!(matches!(
                root_removal.code,
                MikuiErrorCode::MikuiInvalidParameter
            ));

            mikui_app_free(app);
        }
    }

    #[test]
    fn stale_or_fabricated_parent_returns_invalid_not_panic() {
        // Regression test for Codex round-8 P1: a fabricated parent
        // `NodeId` reaching `push_*_unchecked` would `assert!` and abort
        // across the FFI boundary. Every child constructor now validates
        // the parent before mutating; this test exercises all three.
        // SAFETY: single-threaded test.
        unsafe {
            let app = mikui_app_new();
            let stale = MikuiNodeId {
                index: u32::MAX - 1,
                generation: 0,
            };
            let class = CString::new("").unwrap();
            let content = CString::new("hi").unwrap();
            let label = CString::new("ok").unwrap();

            let v = mikui_app_view_child(app, stale, class.as_ptr());
            assert_eq!(v, invalid_node(), "stale parent must surface as invalid");

            let sa = mikui_app_scroll_area_child(app, stale, class.as_ptr());
            assert_eq!(sa, invalid_node(), "stale parent must surface as invalid");

            let t = mikui_app_text_child(
                app,
                stale,
                content.as_ptr(),
                MIKUI_TEXT_BODY,
                class.as_ptr(),
            );
            assert_eq!(t, invalid_node());

            let b = mikui_app_button_child(
                app,
                stale,
                label.as_ptr(),
                MIKUI_BUTTON_PRIMARY,
                class.as_ptr(),
                invalid_action(),
            );
            assert_eq!(b, invalid_node());

            let tf = mikui_app_text_field_child(
                app,
                stale,
                content.as_ptr(),
                content.as_ptr(),
                class.as_ptr(),
                0,
                0,
                ptr::null(),
            );
            assert_eq!(tf, invalid_node(), "stale parent must surface as invalid");

            let ib = mikui_app_image_child_from_bytes(
                app,
                stale,
                TINY_PNG.as_ptr(),
                TINY_PNG.len(),
                MIKUI_IMAGE_FIT_CONTAIN,
                class.as_ptr(),
            );
            assert_eq!(ib, invalid_node(), "stale parent must surface as invalid");

            let it = mikui_app_image_child_from_texture(
                app,
                stale,
                42,
                64,
                32,
                MIKUI_IMAGE_FIT_CONTAIN,
                class.as_ptr(),
            );
            assert_eq!(it, invalid_node(), "stale parent must surface as invalid");

            // Wrong-generation handle (real index, bumped generation) must
            // also be rejected — the entire point of generation counters.
            let root = mikui_app_root(app);
            let wrong_gen = MikuiNodeId {
                index: root.index,
                generation: root.generation.wrapping_add(1),
            };
            let v2 = mikui_app_view_child(app, wrong_gen, class.as_ptr());
            assert_eq!(v2, invalid_node());

            let sa2 = mikui_app_scroll_area_child(app, wrong_gen, class.as_ptr());
            assert_eq!(sa2, invalid_node());

            mikui_app_free(app);
        }
    }

    // -------------------------------------------------------------------------
    // Panic safety (#103): a Rust panic must never unwind across the
    // `extern "C"` boundary. The `test_panic` injection hook fires a synthetic
    // panic inside each wrapper (after entry, before normal return); we assert
    // the type-appropriate, allocation-free fallback comes back and that no
    // unwind reaches this test caller. The hook is `#[cfg(test)]`-only — it
    // adds no exported symbol and no code to release/public builds, and there
    // is no Cargo feature gating it (see the `test_panic` module).
    //
    // The `*const MikuiApp` / `*mut MikuiApp` arguments below are never
    // dereferenced: injection panics ahead of the wrapper body, so passing a
    // dangling/dummy handle is sound here.

    /// A non-null but never-dereferenced app handle for the panic-fallback
    /// tests. Sound only because the injection hook panics before the wrapper
    /// body touches `app`.
    fn dummy_app() -> *mut MikuiApp {
        std::ptr::dangling_mut()
    }

    #[test]
    fn panic_app_new_returns_null() {
        test_panic::arm();
        let app = mikui_app_new();
        assert!(app.is_null(), "panic fallback must be a null pointer");
    }

    #[test]
    fn panic_app_free_swallows_and_returns() {
        // SAFETY: injection panics before the body, so the dummy handle is
        // never reconstructed/freed.
        unsafe {
            test_panic::arm();
            mikui_app_free(dummy_app()); // returns normally after swallowing
        }
    }

    #[test]
    fn panic_app_root_returns_invalid_node() {
        // SAFETY: handle never dereferenced (see module note).
        unsafe {
            test_panic::arm();
            assert_eq!(mikui_app_root(dummy_app()), invalid_node());
        }
    }

    #[test]
    fn panic_view_child_returns_invalid_node() {
        // SAFETY: handle never dereferenced.
        unsafe {
            test_panic::arm();
            let id = mikui_app_view_child(dummy_app(), invalid_node(), ptr::null());
            assert_eq!(id, invalid_node());
        }
    }

    #[test]
    fn panic_scroll_area_child_returns_invalid_node() {
        // SAFETY: handle never dereferenced.
        unsafe {
            test_panic::arm();
            let id = mikui_app_scroll_area_child(dummy_app(), invalid_node(), ptr::null());
            assert_eq!(id, invalid_node());
        }
    }

    #[test]
    fn panic_text_child_returns_invalid_node() {
        // SAFETY: handle never dereferenced.
        unsafe {
            test_panic::arm();
            let id = mikui_app_text_child(
                dummy_app(),
                invalid_node(),
                ptr::null(),
                MIKUI_TEXT_BODY,
                ptr::null(),
            );
            assert_eq!(id, invalid_node());
        }
    }

    #[test]
    fn panic_button_child_returns_invalid_node() {
        // SAFETY: handle never dereferenced.
        unsafe {
            test_panic::arm();
            let id = mikui_app_button_child(
                dummy_app(),
                invalid_node(),
                ptr::null(),
                MIKUI_BUTTON_PRIMARY,
                ptr::null(),
                invalid_action(),
            );
            assert_eq!(id, invalid_node());
        }
    }

    #[test]
    fn panic_image_child_from_bytes_returns_invalid_node() {
        // SAFETY: handle never dereferenced.
        unsafe {
            test_panic::arm();
            let id = mikui_app_image_child_from_bytes(
                dummy_app(),
                invalid_node(),
                TINY_PNG.as_ptr(),
                TINY_PNG.len(),
                MIKUI_IMAGE_FIT_CONTAIN,
                ptr::null(),
            );
            assert_eq!(id, invalid_node());
        }
    }

    #[test]
    fn panic_image_child_from_texture_returns_invalid_node() {
        // SAFETY: handle never dereferenced.
        unsafe {
            test_panic::arm();
            let id = mikui_app_image_child_from_texture(
                dummy_app(),
                invalid_node(),
                42,
                64,
                32,
                MIKUI_IMAGE_FIT_CONTAIN,
                ptr::null(),
            );
            assert_eq!(id, invalid_node());
        }
    }

    #[test]
    fn panic_register_callback_returns_invalid_action() {
        // SAFETY: handle never dereferenced.
        unsafe {
            test_panic::arm();
            let id = mikui_app_register_callback(dummy_app(), None, ptr::null_mut());
            assert_eq!(id, invalid_action());
        }
    }

    #[test]
    fn panic_remove_node_returns_runtime_error_null_message() {
        // SAFETY: handle never dereferenced.
        unsafe {
            test_panic::arm();
            let result = mikui_app_remove_node(dummy_app(), invalid_node());
            assert!(matches!(result.code, MikuiErrorCode::MikuiRuntimeError));
            assert!(result.message.is_null(), "fallback must not allocate");
        }
    }

    #[test]
    fn panic_fire_action_returns_runtime_error_null_message() {
        // SAFETY: handle never dereferenced.
        unsafe {
            test_panic::arm();
            let result = mikui_app_fire_action(dummy_app(), invalid_action());
            assert!(matches!(result.code, MikuiErrorCode::MikuiRuntimeError));
            assert!(result.message.is_null(), "fallback must not allocate");
        }
    }

    #[test]
    fn panic_run_console_returns_runtime_error_null_message() {
        // SAFETY: handle never dereferenced.
        unsafe {
            test_panic::arm();
            let result = mikui_app_run_console(dummy_app());
            assert!(matches!(result.code, MikuiErrorCode::MikuiRuntimeError));
            assert!(result.message.is_null(), "fallback must not allocate");
        }
    }

    #[test]
    fn panic_snapshot_json_returns_null() {
        // SAFETY: handle never dereferenced.
        unsafe {
            test_panic::arm();
            assert!(mikui_app_snapshot_json(dummy_app()).is_null());
        }
    }

    #[test]
    fn panic_free_error_message_swallows_and_returns() {
        // SAFETY: injection panics before the body, so the dummy pointer is
        // never reconstructed/freed.
        unsafe {
            test_panic::arm();
            mikui_free_error_message(std::ptr::dangling_mut());
        }
    }

    #[test]
    fn panic_version_returns_null() {
        test_panic::arm();
        assert!(mikui_version().is_null());
    }

    /// Dummy selector for the panic-injection tests below — never read,
    /// since the injection point fires before the wrapper body touches
    /// any argument (see `dummy_app`'s own doc).
    fn dummy_selector() -> MikuiSelector {
        MikuiSelector {
            kind: MIKUI_SELECTOR_ID,
            text: ptr::null(),
            id: invalid_node(),
        }
    }

    #[test]
    fn panic_text_field_child_returns_invalid_node() {
        // SAFETY: handle never dereferenced.
        unsafe {
            test_panic::arm();
            let id = mikui_app_text_field_child(
                dummy_app(),
                invalid_node(),
                ptr::null(),
                ptr::null(),
                ptr::null(),
                0,
                0,
                ptr::null(),
            );
            assert_eq!(id, invalid_node());
        }
    }

    #[test]
    fn panic_resolve_returns_invalid_node() {
        // SAFETY: handle never dereferenced.
        unsafe {
            test_panic::arm();
            let id = mikui_app_resolve(dummy_app(), dummy_selector());
            assert_eq!(id, invalid_node());
        }
    }

    #[test]
    fn panic_resolve_checked_returns_runtime_error_null_message() {
        // SAFETY: handle/out_node never dereferenced — injection fires
        // before the body touches any argument (see `dummy_app`'s doc).
        unsafe {
            test_panic::arm();
            let result =
                mikui_app_resolve_checked(dummy_app(), dummy_selector(), std::ptr::dangling_mut());
            assert!(matches!(result.code, MikuiErrorCode::MikuiRuntimeError));
            assert!(result.message.is_null(), "fallback must not allocate");
        }
    }

    #[test]
    fn panic_press_returns_runtime_error_null_message() {
        // SAFETY: handle never dereferenced.
        unsafe {
            test_panic::arm();
            let result = mikui_app_press(dummy_app(), dummy_selector());
            assert!(matches!(result.code, MikuiErrorCode::MikuiRuntimeError));
            assert!(result.message.is_null(), "fallback must not allocate");
        }
    }

    #[test]
    fn panic_set_value_returns_runtime_error_null_message() {
        // SAFETY: handle never dereferenced.
        unsafe {
            test_panic::arm();
            let result = mikui_app_set_value(dummy_app(), dummy_selector(), ptr::null());
            assert!(matches!(result.code, MikuiErrorCode::MikuiRuntimeError));
            assert!(result.message.is_null(), "fallback must not allocate");
        }
    }

    #[test]
    fn panic_set_focus_returns_runtime_error_null_message() {
        // SAFETY: handle never dereferenced.
        unsafe {
            test_panic::arm();
            let result = mikui_app_set_focus(dummy_app(), dummy_selector());
            assert!(matches!(result.code, MikuiErrorCode::MikuiRuntimeError));
            assert!(result.message.is_null(), "fallback must not allocate");
        }
    }

    #[test]
    fn injection_disarms_after_one_panic() {
        // The hook fires exactly once per `arm()`, so the next call runs
        // normally — proving the recovery path can't re-enter the injection.
        test_panic::arm();
        assert!(mikui_app_new().is_null());
        let app = mikui_app_new();
        assert!(!app.is_null(), "second call must not panic");
        // SAFETY: `app` came from `mikui_app_new`.
        unsafe { mikui_app_free(app) };
    }

    // ---------------------------------------------------------------------
    // Selector-based interaction driver (#592)
    // ---------------------------------------------------------------------

    fn label_selector(text: &CStr) -> MikuiSelector {
        MikuiSelector {
            kind: MIKUI_SELECTOR_LABEL,
            text: text.as_ptr(),
            id: invalid_node(),
        }
    }

    fn placeholder_selector(text: &CStr) -> MikuiSelector {
        MikuiSelector {
            kind: MIKUI_SELECTOR_PLACEHOLDER,
            text: text.as_ptr(),
            id: invalid_node(),
        }
    }

    fn id_selector(id: MikuiNodeId) -> MikuiSelector {
        MikuiSelector {
            kind: MIKUI_SELECTOR_ID,
            text: ptr::null(),
            id,
        }
    }

    #[test]
    fn resolve_finds_a_button_by_label() {
        // SAFETY: every pointer below is owned by this test.
        unsafe {
            let app = mikui_app_new();
            let root = mikui_app_root(app);
            let empty = CString::new("").unwrap();
            let label = CString::new("Save").unwrap();
            let button = mikui_app_button_child(
                app,
                root,
                label.as_ptr(),
                MIKUI_BUTTON_PRIMARY,
                empty.as_ptr(),
                invalid_action(),
            );
            assert_ne!(button, invalid_node());

            let resolved = mikui_app_resolve(app, label_selector(&label));
            assert_eq!(resolved, button);

            mikui_app_free(app);
        }
    }

    #[test]
    fn resolve_rejects_an_invalid_selector_kind_without_leaking() {
        // Regression: `read_selector`'s `Err` branch allocates a
        // `MikuiResult` message via `MikuiResult::error`; `mikui_app_resolve`
        // returns a bare `MikuiNodeId` and used to discard that `Err`
        // without freeing it (a 100,000-call probe retained 100,000
        // allocations / 3.2MB). `MikuiResult::discard` is the fix — this
        // test can't observe the allocator directly, but exercises the
        // exact leaking path (an out-of-range `kind`) to guard against a
        // future revert dropping the `discard()` call.
        // SAFETY: see `resolve_finds_a_button_by_label`.
        unsafe {
            let app = mikui_app_new();
            let bogus = MikuiSelector {
                kind: 99,
                text: ptr::null(),
                id: invalid_node(),
            };
            assert_eq!(mikui_app_resolve(app, bogus), invalid_node());
            mikui_app_free(app);
        }
    }

    #[test]
    fn text_field_child_rejects_invalid_utf8_without_leaking() {
        // Same leak shape as `resolve_rejects_an_invalid_selector_kind_without_leaking`,
        // through `read_class`'s `Err` branch inside `mikui_app_text_field_child`
        // instead of `read_selector`'s.
        // SAFETY: `invalid_utf8` is a real NUL-terminated buffer; its
        // content is simply not valid UTF-8, which is exactly what
        // `read_class` must reject.
        unsafe {
            let app = mikui_app_new();
            let root = mikui_app_root(app);
            let empty = CString::new("").unwrap();
            let invalid_utf8 = [0x66u8, 0x6f, 0xff, 0x6f, 0x00]; // "fo\xFFo\0"
            let node = mikui_app_text_field_child(
                app,
                root,
                invalid_utf8.as_ptr() as *const c_char,
                empty.as_ptr(),
                empty.as_ptr(),
                0,
                0,
                ptr::null(),
            );
            assert_eq!(node, invalid_node());
            mikui_app_free(app);
        }
    }

    #[test]
    fn resolve_returns_invalid_node_when_nothing_matches() {
        // SAFETY: see `resolve_finds_a_button_by_label`.
        unsafe {
            let app = mikui_app_new();
            let nope = CString::new("nope").unwrap();
            assert_eq!(
                mikui_app_resolve(app, label_selector(&nope)),
                invalid_node()
            );
            mikui_app_free(app);
        }
    }

    #[test]
    fn resolve_checked_invalidates_out_node_on_a_null_app() {
        // Regression: the `app.is_null()` early return used to bail out
        // before `*out_node` was ever touched, leaving a caller's reused
        // output variable at whatever it held before the call — a stale,
        // valid-looking handle rather than the documented invalid
        // sentinel. Seed `out` with a real id first so a no-op write
        // would leave it looking valid, exactly how a reused output
        // variable would in real use.
        unsafe {
            let app = mikui_app_new();
            let root = mikui_app_root(app);
            let mut out = root;
            assert_ne!(out, invalid_node());

            let selector = label_selector(&CString::new("whatever").unwrap());
            let result = mikui_app_resolve_checked(std::ptr::null(), selector, &mut out);
            assert!(matches!(result.code, MikuiErrorCode::MikuiInvalidParameter));
            assert_eq!(
                out,
                invalid_node(),
                "a null app must still invalidate *out_node, not leave it unchanged"
            );
            mikui_free_error_message(result.message as *mut c_char);

            mikui_app_free(app);
        }
    }

    #[test]
    fn resolve_checked_reports_success_and_the_resolved_node() {
        // #592: unlike `mikui_app_resolve`, `_checked` is side-effect-free
        // *and* reports the specific reason on failure — this is the
        // success half.
        // SAFETY: see `resolve_finds_a_button_by_label`.
        unsafe {
            let app = mikui_app_new();
            let root = mikui_app_root(app);
            let empty = CString::new("").unwrap();
            let label = CString::new("Save").unwrap();
            let button = mikui_app_button_child(
                app,
                root,
                label.as_ptr(),
                MIKUI_BUTTON_PRIMARY,
                empty.as_ptr(),
                invalid_action(),
            );
            assert_ne!(button, invalid_node());

            let mut out = invalid_node();
            let result = mikui_app_resolve_checked(app, label_selector(&label), &mut out);
            assert!(matches!(result.code, MikuiErrorCode::MikuiSuccess));
            assert_eq!(out, button);

            mikui_app_free(app);
        }
    }

    #[test]
    fn resolve_checked_distinguishes_not_found_from_ambiguous_without_side_effects() {
        // The actual gap this function closes: `mikui_app_resolve` alone
        // cannot tell these two apart, and probing via `mikui_app_press`
        // would fire a real callback as a side effect of just asking.
        // SAFETY: see `resolve_finds_a_button_by_label`.
        unsafe {
            let app = mikui_app_new();
            let root = mikui_app_root(app);
            let class = CString::new("flex").unwrap();
            let nope = CString::new("nope").unwrap();
            let dup = CString::new("Dup").unwrap();

            let mut out = invalid_node();
            let not_found = mikui_app_resolve_checked(app, label_selector(&nope), &mut out);
            assert!(matches!(
                not_found.code,
                MikuiErrorCode::MikuiSelectorNotFound
            ));
            assert_eq!(out, invalid_node());
            mikui_free_error_message(not_found.message as *mut c_char);

            mikui_app_button_child(
                app,
                root,
                dup.as_ptr(),
                MIKUI_BUTTON_PRIMARY,
                class.as_ptr(),
                invalid_action(),
            );
            mikui_app_button_child(
                app,
                root,
                dup.as_ptr(),
                MIKUI_BUTTON_PRIMARY,
                class.as_ptr(),
                invalid_action(),
            );
            let selector = MikuiSelector {
                kind: MIKUI_SELECTOR_CLASS,
                text: class.as_ptr(),
                id: invalid_node(),
            };
            let ambiguous = mikui_app_resolve_checked(app, selector, &mut out);
            assert!(matches!(
                ambiguous.code,
                MikuiErrorCode::MikuiSelectorAmbiguous
            ));
            assert_eq!(out, invalid_node());
            mikui_free_error_message(ambiguous.message as *mut c_char);

            mikui_app_free(app);
        }
    }

    #[test]
    fn press_reports_selector_not_found_by_code() {
        // #592: `MikuiErrorCode` carries the specific
        // `mikui_runtime::interact::ResolveError`/`InteractError` reason,
        // not just a blanket `MikuiInvalidParameter` — this is the
        // zero-matches case.
        // SAFETY: see `press_via_selector_fires_the_foreign_callback`.
        unsafe {
            let app = mikui_app_new();
            let nope = CString::new("nope").unwrap();
            let result = mikui_app_press(app, label_selector(&nope));
            assert!(matches!(result.code, MikuiErrorCode::MikuiSelectorNotFound));
            mikui_free_error_message(result.message as *mut c_char);
            mikui_app_free(app);
        }
    }

    #[test]
    fn press_reports_selector_ambiguous_by_code() {
        // #592: the many-matches case, distinct from not-found.
        // SAFETY: see `press_via_selector_fires_the_foreign_callback`.
        unsafe {
            let app = mikui_app_new();
            let root = mikui_app_root(app);
            let class = CString::new("flex").unwrap();
            let label = CString::new("Dup").unwrap();
            mikui_app_button_child(
                app,
                root,
                label.as_ptr(),
                MIKUI_BUTTON_PRIMARY,
                class.as_ptr(),
                invalid_action(),
            );
            mikui_app_button_child(
                app,
                root,
                label.as_ptr(),
                MIKUI_BUTTON_PRIMARY,
                class.as_ptr(),
                invalid_action(),
            );
            let selector = MikuiSelector {
                kind: MIKUI_SELECTOR_CLASS,
                text: class.as_ptr(),
                id: invalid_node(),
            };
            let result = mikui_app_press(app, selector);
            assert!(matches!(
                result.code,
                MikuiErrorCode::MikuiSelectorAmbiguous
            ));
            mikui_free_error_message(result.message as *mut c_char);
            mikui_app_free(app);
        }
    }

    #[test]
    fn press_reports_no_action_by_code() {
        // #592: a real, enabled button with no `on_press` registered — the
        // "resolved fine, but nothing to fire" case.
        // SAFETY: see `press_via_selector_fires_the_foreign_callback`.
        unsafe {
            let app = mikui_app_new();
            let root = mikui_app_root(app);
            let empty = CString::new("").unwrap();
            let label = CString::new("NoOp").unwrap();
            mikui_app_button_child(
                app,
                root,
                label.as_ptr(),
                MIKUI_BUTTON_PRIMARY,
                empty.as_ptr(),
                invalid_action(),
            );
            let result = mikui_app_press(app, label_selector(&label));
            assert!(matches!(result.code, MikuiErrorCode::MikuiNoAction));
            mikui_free_error_message(result.message as *mut c_char);
            mikui_app_free(app);
        }
    }

    #[test]
    fn press_via_selector_fires_the_foreign_callback() {
        // The button's `on_press` is a remote (FFI-registered) slot — the
        // same slot kind `remote_console_hook_routes_fire_action_to_the_foreign_callback`
        // above shows `ActionRegistry::fire` alone cannot reach. This is
        // `mikui_app_press`'s whole reason to finish the dispatch through
        // `invoke_foreign_callback` itself rather than only delegating to
        // `mikui_runtime::interact::press`.
        // SAFETY: every pointer below is owned by this test.
        unsafe {
            extern "C" fn cb(data: *mut c_void) {
                let cell = data as *const std::cell::Cell<u32>;
                let c = unsafe { &*cell };
                c.set(c.get() + 1);
            }

            let counter = std::cell::Cell::new(0u32);
            let app = mikui_app_new();
            let root = mikui_app_root(app);
            let action =
                mikui_app_register_callback(app, Some(cb), (&counter) as *const _ as *mut c_void);
            let empty = CString::new("").unwrap();
            let label = CString::new("Save").unwrap();
            let button = mikui_app_button_child(
                app,
                root,
                label.as_ptr(),
                MIKUI_BUTTON_PRIMARY,
                empty.as_ptr(),
                action,
            );
            assert_ne!(button, invalid_node());

            let result = mikui_app_press(app, label_selector(&label));
            assert!(matches!(result.code, MikuiErrorCode::MikuiSuccess));
            assert_eq!(counter.get(), 1);

            mikui_app_free(app);
        }
    }

    #[test]
    fn press_via_selector_can_remove_its_own_button() {
        // The same delete-row reentrancy `a_delete_row_callback_can_remove_its_own_button`
        // covers for `mikui_app_fire_action`, through `mikui_app_press`
        // instead: `mikui_app_press` is its own new path into
        // `invoke_foreign_callback`, with its own `tree.borrow()` scope
        // that must end before the callback runs, or the reentrant
        // `remove_node` below (which borrows `tree` again) panics on an
        // already-borrowed `RefCell`.
        struct DeleteCtx {
            app: *mut MikuiApp,
            button: std::cell::Cell<MikuiNodeId>,
            removal_code: std::cell::Cell<Option<MikuiErrorCode>>,
        }

        extern "C" fn on_delete(data: *mut c_void) {
            let ctx = unsafe { &*(data as *const DeleteCtx) };
            let result = unsafe { mikui_app_remove_node(ctx.app, ctx.button.get()) };
            ctx.removal_code.set(Some(result.code));
        }

        // SAFETY: every pointer below is owned by this test.
        unsafe {
            let app = mikui_app_new();
            let root = mikui_app_root(app);
            let class = CString::new("").unwrap();
            let label = CString::new("delete").unwrap();

            let ctx = DeleteCtx {
                app,
                button: std::cell::Cell::new(invalid_node()),
                removal_code: std::cell::Cell::new(None),
            };
            let action = mikui_app_register_callback(
                app,
                Some(on_delete),
                &ctx as *const DeleteCtx as *mut c_void,
            );
            let button = mikui_app_button_child(
                app,
                root,
                label.as_ptr(),
                MIKUI_BUTTON_PRIMARY,
                class.as_ptr(),
                action,
            );
            ctx.button.set(button);

            let result = mikui_app_press(app, label_selector(&label));
            assert!(
                matches!(result.code, MikuiErrorCode::MikuiSuccess),
                "the outer press must still report success, not a RefCell panic \
                 caught as MikuiRuntimeError: {:?}",
                result.code
            );
            assert!(
                matches!(ctx.removal_code.get(), Some(MikuiErrorCode::MikuiSuccess)),
                "the reentrant remove_node (inside the callback) must itself \
                 succeed: {:?}",
                ctx.removal_code.get()
            );
            assert!(
                matches!(
                    mikui_app_remove_node(app, button).code,
                    MikuiErrorCode::MikuiInvalidParameter
                ),
                "the button must actually be gone after the reentrant removal"
            );

            mikui_app_free(app);
        }
    }

    #[test]
    fn press_via_selector_rejects_a_disabled_button() {
        // SAFETY: see `press_via_selector_fires_the_foreign_callback`.
        unsafe {
            let app = mikui_app_new();
            let root = mikui_app_root(app);
            let empty = CString::new("").unwrap();
            let label = CString::new("Cancel").unwrap();
            let button = mikui_app_button_child_with_disabled(
                app,
                root,
                label.as_ptr(),
                MIKUI_BUTTON_SECONDARY,
                empty.as_ptr(),
                invalid_action(),
                1,
            );
            assert_ne!(button, invalid_node());

            let result = mikui_app_press(app, label_selector(&label));
            assert!(matches!(result.code, MikuiErrorCode::MikuiNodeDisabled));
            mikui_free_error_message(result.message as *mut c_char);

            mikui_app_free(app);
        }
    }

    #[test]
    fn text_field_child_builds_a_field_set_value_and_set_focus_find_it() {
        // SAFETY: every pointer below is owned by this test.
        unsafe {
            let app = mikui_app_new();
            let root = mikui_app_root(app);
            let placeholder = CString::new("Email").unwrap();
            let empty = CString::new("").unwrap();
            let field = mikui_app_text_field_child(
                app,
                root,
                empty.as_ptr(),
                placeholder.as_ptr(),
                empty.as_ptr(),
                0,
                0,
                ptr::null(),
            );
            assert_ne!(field, invalid_node());

            let resolved = mikui_app_resolve(app, placeholder_selector(&placeholder));
            assert_eq!(resolved, field);

            let value = CString::new("hello@example.com").unwrap();
            let result =
                mikui_app_set_value(app, placeholder_selector(&placeholder), value.as_ptr());
            assert!(matches!(result.code, MikuiErrorCode::MikuiSuccess));

            let json_ptr = mikui_app_snapshot_json(app);
            let json = CStr::from_ptr(json_ptr).to_str().unwrap();
            assert!(json.contains("hello@example.com"));
            mikui_free_error_message(json_ptr);

            let app_ref = &*app;
            assert_eq!(app_ref.tree.borrow().focused_text_field(), None);
            let focus_result = mikui_app_set_focus(app, id_selector(field));
            assert!(matches!(focus_result.code, MikuiErrorCode::MikuiSuccess));
            assert_eq!(
                app_ref.tree.borrow().focused_text_field(),
                Some(field.into())
            );

            mikui_app_free(app);
        }
    }

    #[test]
    fn set_value_rejects_a_selector_resolving_to_a_non_text_field() {
        // SAFETY: see `text_field_child_builds_a_field_set_value_and_set_focus_find_it`.
        unsafe {
            let app = mikui_app_new();
            let root = mikui_app_root(app);
            let empty = CString::new("").unwrap();
            let label = CString::new("Save").unwrap();
            let button = mikui_app_button_child(
                app,
                root,
                label.as_ptr(),
                MIKUI_BUTTON_PRIMARY,
                empty.as_ptr(),
                invalid_action(),
            );
            assert_ne!(button, invalid_node());

            let value = CString::new("x").unwrap();
            let result = mikui_app_set_value(app, label_selector(&label), value.as_ptr());
            assert!(matches!(result.code, MikuiErrorCode::MikuiWrongNodeKind));
            mikui_free_error_message(result.message as *mut c_char);

            mikui_app_free(app);
        }
    }

    #[test]
    fn a_password_field_is_masked_in_the_snapshot_json() {
        use mikui_runtime::{snapshot::TreeSnapshot, NodeKind, TextFieldKind};

        let secret = "pä日ss-Zq9";
        let make_password = |tree: &mut AppTree, id| {
            let NodeKind::TextField(field) = &mut tree.get_mut(id).unwrap().kind else {
                panic!("not a text field");
            };
            field.kind = TextFieldKind::Password;
            tree.set_text_field_value(id, secret, 7, Some(9));
        };

        let mut tree = AppTree::new();
        let root = tree.root();
        let id = tree
            .push_text_field(root, "", "Password", "", false, false, None)
            .unwrap();
        make_password(&mut tree, id);

        // SAFETY: every pointer below is owned by this test.
        unsafe {
            let app = mikui_app_new();
            let root = mikui_app_root(app);
            let placeholder = CString::new("Password").unwrap();
            let empty = CString::new("").unwrap();
            let field = mikui_app_text_field_child(
                app,
                root,
                empty.as_ptr(),
                placeholder.as_ptr(),
                empty.as_ptr(),
                0,
                0,
                ptr::null(),
            );
            assert_ne!(field, invalid_node());
            make_password(&mut (*app).tree.borrow_mut(), field.into());

            let json_ptr = mikui_app_snapshot_json(app);
            let json = CStr::from_ptr(json_ptr).to_str().unwrap();
            for part in ["pä", "日", "Zq9"] {
                assert!(!json.contains(part), "{part:?} is in {json}");
            }
            assert!(json.contains(r#""field_kind":"password""#));
            assert_eq!(json, TreeSnapshot::of(&tree).to_json());
            mikui_free_error_message(json_ptr);
            mikui_app_free(app);
        }
    }
}
