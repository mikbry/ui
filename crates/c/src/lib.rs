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

use std::cell::RefCell;
use std::ffi::{c_char, c_int, c_void, CStr, CString};
use std::panic::AssertUnwindSafe;
use std::ptr;

use mikui_runtime::{ActionId, AppTree, ButtonVariant, NodeId, StyleClass, TextVariant};

/// Opaque app handle. The runtime tree lives inside a `RefCell` so the FFI
/// can mutate it through `*mut MikuiApp` without taking a Rust `&mut` across
/// the boundary.
pub struct MikuiApp {
    tree: RefCell<AppTree>,
    /// Foreign callbacks the host registered through
    /// [`mikui_app_register_callback`]. Indexed by `ActionId.index()`.
    /// Generation is stored alongside so we can ignore stale fires.
    callbacks: RefCell<Vec<Option<ForeignCallback>>>,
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
        };
        Box::into_raw(Box::new(app))
    })
}

/// Free a mikui application.
#[no_mangle]
pub unsafe extern "C" fn mikui_app_free(app: *mut MikuiApp) {
    ffi_guard((), || {
        if app.is_null() {
            return;
        }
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

/// Remove `node` and every descendant from the tree, unregistering any
/// action a removed `Button` held (#83). Returns `MikuiErrorCode::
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
    // explicit `mikui_app_fire_action` call already does. Installed before
    // taking the `&mut *app` borrow just below, not alongside it.
    install_remote_console_hook(app);
    // SAFETY: caller guarantees `app` was produced by `mikui_app_new`.
    let app_ref = unsafe { &mut *app };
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

#[cfg(test)]
mod tests {
    use super::*;
    use std::ffi::CString;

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
}
