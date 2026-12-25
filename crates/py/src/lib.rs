//! Python bindings for mikui — handle-based, runtime-backed.
//!
//! Sprint 4 rewrite: replaces the v0.4.x flat `add_view` / `add_text` /
//! `add_button` shape with a nested handle-based API that builds into the
//! same [`mikui_runtime::AppTree`] every other binding consumes:
//!
//! ```python
//! import mikui
//!
//! app = mikui.App()
//! root = app.root()
//! header = app.view_child(root, "border-b")
//! app.text_child(header, "Title", mikui.TEXT_HEADING_1, "text-xl")
//!
//! def on_click():
//!     print("clicked")
//!
//! action = app.register_callback(on_click)
//! app.button_child(header, "OK", mikui.BUTTON_PRIMARY, "", action)
//!
//! app.run_console()
//! ```
//!
//! Bumped to PyO3 0.28.3 (was 0.22). The new `Bound`-based API is required;
//! the older `&PyAny` patterns no longer compile. This bump unblocks Python
//! 3.14 (audit Phase 5 Task 24).

// mikui-py drives the entire PyO3 surface through the safe `Bound` API and
// holds zero `unsafe` blocks. `forbid` (not `deny`) locks that in: the
// sibling `mikui-c` crate carries hand-audited `unsafe` FFI, so it can only
// reach for `deny(unsafe_op_in_unsafe_fn)`; mikui-py has no such regions, so
// it makes the stronger promise and fails the build if any `unsafe` ever
// appears (audit round 4 §3 Rec 1).
#![forbid(unsafe_code)]
// `#[pyclass(..., from_py_object)]` (PyNodeId, PyActionId below) expands to a
// `FromPyObject` impl that calls `Clone::clone` on `&Self` unconditionally —
// pyo3-macros-backend's own generated code (`extract_pyclass_with_clone` in
// `pyclass.rs`), spanned back onto the `from_py_object` keyword so clippy
// attributes the `clone_on_copy` lint to our attribute site even though we
// never write the call ourselves. Crate-wide allow since the lint is on
// macro-generated code, not any hand-written `.clone()` in this crate.
#![allow(clippy::clone_on_copy)]

use mikui_runtime::interact::{self, Selector};
use mikui_runtime::{
    ActionId, AppTree, ButtonVariant, ImageFit, ImageSource, NodeId, StyleClass, TextVariant,
    TextureHandle,
};
use pyo3::prelude::*;
use std::cell::RefCell;
use std::rc::Rc;

/// `repr(transparent)` wrapper exposing the runtime `NodeId` as a Python
/// class. The two `u32` fields are accessible from Python as `.index` /
/// `.generation` so test code can compare ids.
#[pyclass(frozen, eq, hash, from_py_object)]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct PyNodeId {
    #[pyo3(get)]
    pub index: u32,
    #[pyo3(get)]
    pub generation: u32,
}

impl From<NodeId> for PyNodeId {
    fn from(id: NodeId) -> Self {
        Self {
            index: id.index(),
            generation: id.generation(),
        }
    }
}

impl From<PyNodeId> for NodeId {
    fn from(id: PyNodeId) -> Self {
        NodeId::from_raw(id.index, id.generation)
    }
}

#[pymethods]
impl PyNodeId {
    fn __repr__(&self) -> String {
        format!(
            "NodeId(index={}, generation={})",
            self.index, self.generation
        )
    }
}

/// Action id mirror.
#[pyclass(frozen, eq, hash, from_py_object)]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct PyActionId {
    #[pyo3(get)]
    pub index: u32,
    #[pyo3(get)]
    pub generation: u32,
}

impl From<ActionId> for PyActionId {
    fn from(id: ActionId) -> Self {
        Self {
            index: id.index(),
            generation: id.generation(),
        }
    }
}

impl From<PyActionId> for ActionId {
    fn from(id: PyActionId) -> Self {
        ActionId::from_raw(id.index, id.generation)
    }
}

#[pymethods]
impl PyActionId {
    fn __repr__(&self) -> String {
        format!(
            "ActionId(index={}, generation={})",
            self.index, self.generation
        )
    }
}

/// Owned mirror of `mikui_runtime::interact::Selector<'_>` (#592). A
/// Python-facing class with one factory per variant
/// (`label`/`placeholder`/`class_`/`id`) rather than a bare tagged struct —
/// `Selector<'a>` borrows `&'a str`, which PyO3 cannot expose as a Python
/// value directly, so this class owns the backing `String` instead and
/// builds the borrowed `Selector` on demand, right before an `App` method
/// hands it to `mikui_runtime::interact`.
#[pyclass(frozen, name = "Selector", from_py_object)]
#[derive(Clone, Debug)]
pub struct PySelector(SelectorKind);

#[derive(Clone, Debug)]
enum SelectorKind {
    Label(String),
    Placeholder(String),
    Class(String),
    Id(PyNodeId),
}

#[pymethods]
impl PySelector {
    /// A `Button`'s visible label, or a `Text` node's content, matched
    /// exactly.
    #[staticmethod]
    pub fn label(text: &str) -> Self {
        Self(SelectorKind::Label(text.to_string()))
    }

    /// A `TextField`'s placeholder, matched exactly.
    #[staticmethod]
    pub fn placeholder(text: &str) -> Self {
        Self(SelectorKind::Placeholder(text.to_string()))
    }

    /// One whitespace-separated token in the node's raw class string,
    /// matched exactly. Named `class_` (not `class`, a Python keyword).
    #[staticmethod]
    pub fn class_(token: &str) -> Self {
        Self(SelectorKind::Class(token.to_string()))
    }

    /// The `NodeId` handle itself — see
    /// `mikui_runtime::interact::Selector::Id`'s own doc for why a caller
    /// that already has one still goes through this path.
    #[staticmethod]
    pub fn id(node_id: PyNodeId) -> Self {
        Self(SelectorKind::Id(node_id))
    }

    fn __repr__(&self) -> String {
        match &self.0 {
            SelectorKind::Label(s) => format!("Selector.label({s:?})"),
            SelectorKind::Placeholder(s) => format!("Selector.placeholder({s:?})"),
            SelectorKind::Class(s) => format!("Selector.class_({s:?})"),
            SelectorKind::Id(id) => format!("Selector.id({id:?})"),
        }
    }
}

impl PySelector {
    fn as_selector(&self) -> Selector<'_> {
        match &self.0 {
            SelectorKind::Label(s) => Selector::Label(s),
            SelectorKind::Placeholder(s) => Selector::Placeholder(s),
            SelectorKind::Class(s) => Selector::Class(s),
            SelectorKind::Id(id) => Selector::Id((*id).into()),
        }
    }
}

/// Python wrapper for an `AppTree`.
///
/// `unsendable` because the runtime is single-threaded by design (Codex
/// anti-pattern guard — `ActionRegistry` is not `Send + Sync`). Python
/// callers must stay on one thread; PyO3 enforces this at runtime.
#[pyclass(unsendable)]
pub struct App {
    tree: Rc<RefCell<AppTree>>,
    /// Parallel callback table; same shape as the C binding's. Keyed by
    /// `ActionId.index()`, generation tracked alongside.
    callbacks: Rc<RefCell<Vec<Option<PyCallback>>>>,
}

struct PyCallback {
    func: Py<PyAny>,
    generation: u32,
}

#[pymethods]
impl App {
    #[new]
    pub fn new() -> Self {
        Self {
            tree: Rc::new(RefCell::new(AppTree::new())),
            callbacks: Rc::new(RefCell::new(Vec::new())),
        }
    }

    /// Return the synthetic root id. Children must attach under this or a
    /// descendant of this.
    pub fn root(&self) -> PyNodeId {
        self.tree.borrow().root().into()
    }

    /// Append a `View` under `parent`. `class_name` is optional.
    #[pyo3(signature = (parent, class_name=""))]
    pub fn view_child(&self, parent: PyNodeId, class_name: &str) -> PyResult<PyNodeId> {
        let style = StyleClass::from_str(class_name);
        style
            .parse()
            .map_err(|e| PyErr::new::<pyo3::exceptions::PyValueError, _>(e.to_string()))?;
        let mut tree = self.tree.borrow_mut();
        // P1 guard (Codex round 8): refuse stale parent handles before
        // reaching the runtime's `assert!`-on-invalid-parent path. PyO3
        // catches panics but turns them into PanicException, which is a
        // much worse diagnostic than a typed `PyValueError`.
        if tree.get(parent.into()).is_none() {
            return Err(PyErr::new::<pyo3::exceptions::PyValueError, _>(
                "stale or invalid parent NodeId",
            ));
        }
        let id = tree.push_view_unchecked(parent.into(), style);
        Ok(id.into())
    }

    /// Append a `ScrollArea` under `parent` (#339) — a viewport-clipping
    /// container. Mirrors [`Self::view_child`] exactly; the only
    /// difference is the `NodeKind` tag a layout engine/renderer dispatches
    /// on. `class_name` is optional.
    #[pyo3(signature = (parent, class_name=""))]
    pub fn scroll_area_child(&self, parent: PyNodeId, class_name: &str) -> PyResult<PyNodeId> {
        let style = StyleClass::from_str(class_name);
        style
            .parse()
            .map_err(|e| PyErr::new::<pyo3::exceptions::PyValueError, _>(e.to_string()))?;
        let mut tree = self.tree.borrow_mut();
        // P1 guard — see `view_child`.
        if tree.get(parent.into()).is_none() {
            return Err(PyErr::new::<pyo3::exceptions::PyValueError, _>(
                "stale or invalid parent NodeId",
            ));
        }
        let id = tree.push_scroll_area_unchecked(parent.into(), style);
        Ok(id.into())
    }

    /// Append a `Text` under `parent`.
    #[pyo3(signature = (parent, content, variant, class_name=""))]
    pub fn text_child(
        &self,
        parent: PyNodeId,
        content: &str,
        variant: i32,
        class_name: &str,
    ) -> PyResult<PyNodeId> {
        let variant = TextVariant::from_ffi(variant)
            .map_err(|e| PyErr::new::<pyo3::exceptions::PyValueError, _>(e.to_string()))?;
        let style = StyleClass::from_str(class_name);
        style
            .parse()
            .map_err(|e| PyErr::new::<pyo3::exceptions::PyValueError, _>(e.to_string()))?;
        let mut tree = self.tree.borrow_mut();
        // P1 guard — see `view_child`.
        if tree.get(parent.into()).is_none() {
            return Err(PyErr::new::<pyo3::exceptions::PyValueError, _>(
                "stale or invalid parent NodeId",
            ));
        }
        let id = tree.push_text_unchecked(parent.into(), content, variant, style);
        Ok(id.into())
    }

    /// Append a `Button` under `parent`. `disabled` (#245) dims the button
    /// on every backend and suppresses UI activation of `on_press`.
    /// Explicit `fire_action` calls still work. Defaults to enabled.
    #[pyo3(signature = (parent, label, variant, class_name="", on_press=None, disabled=false))]
    #[allow(clippy::too_many_arguments)]
    pub fn button_child(
        &self,
        parent: PyNodeId,
        label: &str,
        variant: i32,
        class_name: &str,
        on_press: Option<PyActionId>,
        disabled: bool,
    ) -> PyResult<PyNodeId> {
        let variant = ButtonVariant::from_ffi(variant)
            .map_err(|e| PyErr::new::<pyo3::exceptions::PyValueError, _>(e.to_string()))?;
        let style = StyleClass::from_str(class_name);
        style
            .parse()
            .map_err(|e| PyErr::new::<pyo3::exceptions::PyValueError, _>(e.to_string()))?;
        let action = on_press.map(|a| a.into());
        let mut tree = self.tree.borrow_mut();
        // P1 guard — see `view_child`.
        if tree.get(parent.into()).is_none() {
            return Err(PyErr::new::<pyo3::exceptions::PyValueError, _>(
                "stale or invalid parent NodeId",
            ));
        }
        let id = tree.push_button_with_disabled_unchecked(
            parent.into(),
            label,
            variant,
            style,
            action,
            disabled,
        );
        Ok(id.into())
    }

    /// Append a `TextField` under `parent` (#592 follow-up to #312's
    /// runtime shape): the node kind `set_value`/`set_focus` operate on.
    /// `id` is the HTML `id` attribute `mikui-web` sets on the rendered
    /// `<input>` when present; `None` renders none.
    #[pyo3(signature = (parent, value="", placeholder="", class_name="", disabled=false, invalid=false, id=None))]
    #[allow(clippy::too_many_arguments)]
    pub fn text_field_child(
        &self,
        parent: PyNodeId,
        value: &str,
        placeholder: &str,
        class_name: &str,
        disabled: bool,
        invalid: bool,
        id: Option<String>,
    ) -> PyResult<PyNodeId> {
        let style = StyleClass::from_str(class_name);
        style
            .parse()
            .map_err(|e| PyErr::new::<pyo3::exceptions::PyValueError, _>(e.to_string()))?;
        let mut tree = self.tree.borrow_mut();
        // P1 guard — see `view_child`.
        if tree.get(parent.into()).is_none() {
            return Err(PyErr::new::<pyo3::exceptions::PyValueError, _>(
                "stale or invalid parent NodeId",
            ));
        }
        let node_id = tree.push_text_field_unchecked(
            parent.into(),
            value,
            placeholder,
            style,
            disabled,
            invalid,
            id,
        );
        Ok(node_id.into())
    }

    /// Append an `Image` under `parent`, sourced from already-encoded PNG
    /// or WebP `bytes` (#320, mirroring `mikui_core::components::Image::
    /// from_encoded` at the FFI layer). Sniffs the format and decodes once
    /// to recover width/height — `bytes` itself (not the decoded pixels)
    /// becomes the node's source, so a backend with its own decoder never
    /// pays for a redundant decode. Raises `PyValueError` if `bytes` does
    /// not decode as a recognized format.
    #[pyo3(signature = (parent, bytes, fit, class_name=""))]
    pub fn image_child_from_bytes(
        &self,
        parent: PyNodeId,
        bytes: &[u8],
        fit: i32,
        class_name: &str,
    ) -> PyResult<PyNodeId> {
        let fit = ImageFit::from_ffi(fit)
            .map_err(|e| PyErr::new::<pyo3::exceptions::PyValueError, _>(e.to_string()))?;
        let style = StyleClass::from_str(class_name);
        style
            .parse()
            .map_err(|e| PyErr::new::<pyo3::exceptions::PyValueError, _>(e.to_string()))?;
        let format = mikui_core::image::sniff_format(bytes)
            .map_err(|e| PyErr::new::<pyo3::exceptions::PyValueError, _>(e.to_string()))?;
        let decoded = mikui_core::image::decode_rgba8(bytes, format)
            .map_err(|e| PyErr::new::<pyo3::exceptions::PyValueError, _>(e.to_string()))?;
        let source = ImageSource::Encoded {
            format,
            bytes: bytes.to_vec(),
        };
        let mut tree = self.tree.borrow_mut();
        // P1 guard — see `view_child`.
        if tree.get(parent.into()).is_none() {
            return Err(PyErr::new::<pyo3::exceptions::PyValueError, _>(
                "stale or invalid parent NodeId",
            ));
        }
        let id = tree.push_image_unchecked(
            parent.into(),
            source,
            fit,
            decoded.width,
            decoded.height,
            style,
        );
        Ok(id.into())
    }

    /// Append an `Image` under `parent`, sourced from a GPU texture the
    /// host already registered with its own renderer (#320, mirroring
    /// `mikui_core::components::Image::from_texture` at the FFI layer —
    /// this crate never touches a real GPU resource to ask a texture its
    /// size). `width`/`height` are the host's own.
    #[pyo3(signature = (parent, handle, width, height, fit, class_name=""))]
    #[allow(clippy::too_many_arguments)]
    pub fn image_child_from_texture(
        &self,
        parent: PyNodeId,
        handle: u64,
        width: u32,
        height: u32,
        fit: i32,
        class_name: &str,
    ) -> PyResult<PyNodeId> {
        let fit = ImageFit::from_ffi(fit)
            .map_err(|e| PyErr::new::<pyo3::exceptions::PyValueError, _>(e.to_string()))?;
        let style = StyleClass::from_str(class_name);
        style
            .parse()
            .map_err(|e| PyErr::new::<pyo3::exceptions::PyValueError, _>(e.to_string()))?;
        let mut tree = self.tree.borrow_mut();
        // P1 guard — see `view_child`.
        if tree.get(parent.into()).is_none() {
            return Err(PyErr::new::<pyo3::exceptions::PyValueError, _>(
                "stale or invalid parent NodeId",
            ));
        }
        let id = tree.push_image_unchecked(
            parent.into(),
            ImageSource::Texture(TextureHandle(handle)),
            fit,
            width,
            height,
            style,
        );
        Ok(id.into())
    }

    /// Remove `id` and every descendant from the tree, unregistering any
    /// action a removed `Button` held (#83) that no other node names. Raises `PyValueError` if `id`
    /// is stale/missing or names the root (the root has no parent to
    /// detach from and the tree always carries exactly one).
    pub fn remove_node(&self, id: PyNodeId) -> PyResult<()> {
        let removed = {
            let mut tree = self.tree.borrow_mut();
            tree.remove_node(id.into()).is_some()
        };
        if !removed {
            return Err(PyErr::new::<pyo3::exceptions::PyValueError, _>(
                "node id is stale, missing, or the root",
            ));
        }
        // The runtime already unregistered any action a removed Button
        // held — drop this binding's own callback-table entry for it too
        // (#83), so the `Py<PyAny>` callable doesn't stay referenced
        // indefinitely.
        self.sweep_stale_callbacks();
        Ok(())
    }

    /// Register a Python callable as an action callback. Returns an
    /// `ActionId` the host passes to `button_child`. The callable is
    /// kept alive on the Rust side via `Py<PyAny>`.
    pub fn register_callback(&self, func: Py<PyAny>) -> PyActionId {
        let id = self.tree.borrow_mut().actions_mut().register_remote();
        let idx = id.index() as usize;
        let mut callbacks = self.callbacks.borrow_mut();
        if callbacks.len() <= idx {
            callbacks.resize_with(idx + 1, || None);
        }
        callbacks[idx] = Some(PyCallback {
            func,
            generation: id.generation(),
        });
        id.into()
    }

    /// Fire an action by id. Used in tests; production renderers fire on
    /// real user interaction.
    pub fn fire_action(&self, py: Python<'_>, id: PyActionId) -> PyResult<()> {
        Self::invoke_callback(&self.tree, &self.callbacks, py, id.into())
    }

    /// Resolve `selector` (#592) to exactly one live node. Raises
    /// `PyValueError` if it matched zero or more than one — the message
    /// names which (`mikui_runtime::interact::ResolveError`'s own
    /// `Display`).
    pub fn resolve(&self, selector: &PySelector) -> PyResult<PyNodeId> {
        let tree = self.tree.borrow();
        interact::resolve(&tree, selector.as_selector())
            .map(PyNodeId::from)
            .map_err(|e| PyErr::new::<pyo3::exceptions::PyValueError, _>(e.to_string()))
    }

    /// Resolve `selector` to an enabled `Button` with a registered
    /// `on_press` and fire it — the Python-equivalent of a real click,
    /// through a selector instead of the `ActionId` `fire_action` already
    /// takes.
    ///
    /// `mikui_runtime::interact::press` only fires a *locally* registered
    /// action (see its own `PressOutcome` doc) — every button this
    /// binding builds registers through `register_callback` instead, a
    /// remote slot `interact::press` alone cannot reach. This finishes
    /// that dispatch through the same `invoke_callback` path `fire_action`
    /// uses.
    pub fn press(&self, py: Python<'_>, selector: &PySelector) -> PyResult<()> {
        let action = {
            // Scoped so the `tree` borrow is dropped before the Python
            // callable runs below — see `invoke_callback`'s own doc on why
            // that matters (a reentrant call back into this `App`).
            let tree = self.tree.borrow();
            interact::press(&tree, selector.as_selector())
                .map_err(|e| PyErr::new::<pyo3::exceptions::PyValueError, _>(e.to_string()))?
                .action
        };
        Self::invoke_callback(&self.tree, &self.callbacks, py, action)
    }

    /// Resolve `selector` to an enabled `TextField` and replace its value
    /// — the Python-equivalent of typing into it. See
    /// `mikui_runtime::interact::set_value`.
    pub fn set_value(&self, selector: &PySelector, value: &str) -> PyResult<()> {
        let mut tree = self.tree.borrow_mut();
        interact::set_value(&mut tree, selector.as_selector(), value)
            .map_err(|e| PyErr::new::<pyo3::exceptions::PyValueError, _>(e.to_string()))
    }

    /// Resolve `selector` to an enabled `TextField` and focus it — the
    /// Python-equivalent of a click/Tab landing on it. See
    /// `mikui_runtime::interact::set_focus`.
    pub fn set_focus(&self, selector: &PySelector) -> PyResult<()> {
        let mut tree = self.tree.borrow_mut();
        interact::set_focus(&mut tree, selector.as_selector())
            .map_err(|e| PyErr::new::<pyo3::exceptions::PyValueError, _>(e.to_string()))
    }

    /// Number of live nodes in the tree (includes the synthetic root).
    pub fn node_count(&self) -> usize {
        self.tree.borrow().len()
    }

    /// Canonical JSON snapshot. Identical to `mikui_app_snapshot_json` on the
    /// C side — the parity gate compares the two.
    pub fn snapshot_json(&self) -> String {
        let tree = self.tree.borrow();
        let snapshot = mikui_runtime::snapshot::TreeSnapshot::of(&tree);
        snapshot.to_json()
    }

    /// Run the application via the real console backend. Hands the
    /// runtime `AppTree` to `mikui_console::Mikui::from_core` and invokes
    /// its interactive loop. The Codex round-8 regression (Sprint 4
    /// round-7 shipped a stub `println!` summary instead of the real
    /// backend) is corrected here.
    ///
    /// Requires the `console` feature (default). Consumes the tree —
    /// after a successful return, the `App` is empty and should be
    /// dropped.
    #[cfg(feature = "console")]
    pub fn run_console(&self) -> PyResult<()> {
        let core = self.build_console_core();
        let console = mikui_console::Mikui::from_core(core).map_err(|e| {
            PyErr::new::<pyo3::exceptions::PyRuntimeError, _>(format!(
                "console backend init failed: {e}"
            ))
        })?;
        console.run().map_err(|e| {
            PyErr::new::<pyo3::exceptions::PyRuntimeError, _>(format!("console run failed: {e}"))
        })
    }

    /// Fallback when the `console` feature is disabled.
    #[cfg(not(feature = "console"))]
    pub fn run_console(&self) -> PyResult<()> {
        Err(PyErr::new::<pyo3::exceptions::PyRuntimeError, _>(
            "mikui-py was built without the `console` feature",
        ))
    }
}

impl Default for App {
    fn default() -> Self {
        Self::new()
    }
}

// Rust-only helpers — callable from integration tests in `tests/` that
// run without a live Python interpreter. PyO3's `#[pymethods]` block
// generates Python dispatchers; methods in a *plain* `impl App` block are
// invisible to Python.
impl App {
    /// Construct an `App` without going through Python's `__new__`.
    /// `App::new()` itself is already a plain Rust function (PyO3 marks
    /// it `#[new]` but the body is callable from Rust); this alias exists
    /// for clarity in test code.
    pub fn new_for_test() -> Self {
        Self::new()
    }

    /// Allocate an action id with no Python callback — used by the
    /// byte-identical parity test in `tests/parity.rs`, which can't
    /// construct a `Py<PyAny>` without a live interpreter.
    ///
    /// Behaves identically to [`Self::register_callback`] from the
    /// runtime's perspective: it bumps the `ActionRegistry`'s
    /// `register_remote` slot. The callback table on the Python side
    /// stays empty for this id (firing it from Python would be a no-op).
    pub fn register_remote_action_for_test(&self) -> PyActionId {
        self.tree
            .borrow_mut()
            .actions_mut()
            .register_remote()
            .into()
    }

    /// The currently-focused `TextField`, if any — used by the
    /// `set_focus` parity test in `tests/parity.rs`, which has no other
    /// way from outside this crate to observe `AppTree::focused_text_field`
    /// (#592).
    pub fn focused_text_field_for_test(&self) -> Option<PyNodeId> {
        self.tree.borrow().focused_text_field().map(PyNodeId::from)
    }

    /// Turn the `TextField` `id` into a password field holding `value`.
    /// The Python API takes no field kind.
    pub fn set_password_for_test(
        &self,
        id: PyNodeId,
        value: &str,
        caret: usize,
        anchor: Option<usize>,
    ) {
        let mut tree = self.tree.borrow_mut();
        let id = id.into();
        let Some(mikui_runtime::NodeKind::TextField(field)) =
            tree.get_mut(id).map(|node| &mut node.kind)
        else {
            panic!("not a text field");
        };
        field.kind = mikui_runtime::TextFieldKind::Password;
        tree.set_text_field_value(id, value, caret, anchor);
    }

    /// Look up `id` in `callbacks` and invoke the stored Python callable.
    /// Shared by [`Self::fire_action`] (explicit, host-driven firing) and
    /// the remote console hook [`Self::install_remote_console_hook`]
    /// installs (#594, mirroring mikui-c's `invoke_foreign_callback` from
    /// #562), so a real interactive dispatch through the console loop
    /// reaches the same Python callable a direct `fire_action` call does.
    ///
    /// Consults the runtime registry first, and drops that borrow before
    /// calling into Python (#83) — `sweep_stale_callbacks` clears this
    /// binding's own table on removal, but only from `remove_node`;
    /// asking the registry directly here is what actually rejects a
    /// stale id if this is ever reached without that sweep having run.
    /// The `callbacks` borrow is scoped the same way, and dropped before
    /// `func.call0` runs, since the Python callable may re-enter the
    /// tree (e.g. `app.remove_node` on its own button, the delete-row
    /// pattern) and needs a fresh `borrow_mut` on these same `RefCell`s.
    /// `clone_ref` is a cheap refcount bump, not a deep clone of the
    /// underlying callable.
    fn invoke_callback(
        tree: &Rc<RefCell<AppTree>>,
        callbacks: &Rc<RefCell<Vec<Option<PyCallback>>>>,
        py: Python<'_>,
        id: ActionId,
    ) -> PyResult<()> {
        let is_live = tree.borrow().actions().contains(id);
        if !is_live {
            return Err(PyErr::new::<pyo3::exceptions::PyValueError, _>(
                "stale or removed action id",
            ));
        }
        let func = {
            let callbacks = callbacks.borrow();
            let Some(slot) = callbacks.get(id.index() as usize) else {
                return Err(PyErr::new::<pyo3::exceptions::PyValueError, _>(
                    "unknown action id",
                ));
            };
            let Some(cb) = slot else {
                return Err(PyErr::new::<pyo3::exceptions::PyValueError, _>(
                    "empty action id",
                ));
            };
            if cb.generation != id.generation() {
                return Err(PyErr::new::<pyo3::exceptions::PyValueError, _>(
                    "stale action id",
                ));
            }
            cb.func.clone_ref(py)
        };
        func.call0(py)?;
        Ok(())
    }

    /// Install the hook that routes a live *remote* action's
    /// `AppTree::fire_action` dispatch — the exact call a real
    /// interactive activation makes (`mikui_console`'s
    /// `activate_selected`) — to this binding's own Python-callback table
    /// via [`Self::invoke_callback`] (#594). Mirrors mikui-c's
    /// `install_remote_console_hook` from #562. Must run before
    /// `run_console` moves the tree out of `self.tree` so the hook
    /// travels with it.
    ///
    /// ## The empty-placeholder problem (#562 follow-up, mirrored here)
    ///
    /// Once the tree moves, `self.tree` no longer holds the live tree the
    /// console is actually running — it holds the empty `AppTree::new()`
    /// placeholder `run_console`'s `mem::replace` leaves behind. A Python
    /// callback fired through this hook commonly re-enters the binding
    /// (e.g. `app.remove_node` on its own button), and every one of those
    /// methods reads `self.tree` — so without help, a reentrant call
    /// during a real console session would observe only the empty
    /// placeholder.
    ///
    /// The hook gets `&mut AppTree` — the SAME storage the console keeps
    /// rendering from (see `AppTree::fire_action`) — specifically so it
    /// can paper over this: `mem::swap` that live tree into `self.tree`
    /// for the duration of the Python callback, so every reentrant method
    /// call sees and mutates the real data, then swap back so the
    /// console's own tree ends up with whatever the callback changed.
    /// `self.tree` is empty again as soon as the hook returns, consistent
    /// with the before-this-call invariant.
    ///
    /// Captures `Rc` clones of `self.tree`/`self.callbacks` rather than a
    /// raw pointer (mikui-c's approach) — both point at the same
    /// `RefCell`s `self` holds, and cloning an `Rc` keeps this crate's
    /// `#![forbid(unsafe_code)]` intact.
    #[cfg(feature = "console")]
    fn install_remote_console_hook(&self) {
        let tree = Rc::clone(&self.tree);
        let callbacks = Rc::clone(&self.callbacks);
        self.tree.borrow_mut().actions_mut().set_remote_hook(
            move |live_tree: &mut AppTree, id: ActionId| {
                std::mem::swap(&mut *tree.borrow_mut(), live_tree);
                Python::attach(|py| {
                    // No Python caller is on the stack to propagate an
                    // `Err` to here (unlike `fire_action`) — print the
                    // traceback for visibility rather than silently
                    // discarding it. `PyErr::display` (not `::print`):
                    // `print` calls `PyErr_PrintEx`, which special-cases
                    // `SystemExit` by exiting the whole process — a
                    // callback that calls `sys.exit()` would kill the
                    // console mid-session with the terminal left in raw
                    // mode. `display` only prints the traceback, with no
                    // such special-casing.
                    if let Err(err) = Self::invoke_callback(&tree, &callbacks, py, id) {
                        err.display(py);
                    }
                });
                std::mem::swap(&mut *tree.borrow_mut(), live_tree);
            },
        );
    }

    /// Install the console hook and hand the tree off to a fresh
    /// `mikui_core::components::Mikui`, exactly as `run_console` needs
    /// for its blocking `console.run()` loop — split out so a test can
    /// drive the SAME production sequence (hook installed, tree moved,
    /// placeholder left behind) without needing a real terminal (#594,
    /// mirroring mikui-c's `build_console_core` from its #562 follow-up).
    ///
    /// `pub` (unlike mikui-c's private counterpart, whose tests live
    /// inline in the same file) so the integration tests in `tests/`
    /// — which need a live Python interpreter and so live behind the
    /// `parity-test` feature — can reach it from outside this crate.
    #[cfg(feature = "console")]
    pub fn build_console_core(&self) -> mikui_core::components::Mikui {
        // #594: install the remote-console hook before the tree below
        // moves out of `self.tree`, so it travels with the real tree
        // into the console loop and real interactive activation
        // (`mikui_console`'s `activate_selected`, via
        // `AppTree::fire_action`) reaches a registered Python callback
        // the same way an explicit `fire_action` call already does.
        self.install_remote_console_hook();
        let tree = std::mem::replace(&mut *self.tree.borrow_mut(), AppTree::new());
        mikui_core::components::Mikui::with_tree(tree)
    }

    /// Drop every `callbacks` table entry whose `ActionId` no longer
    /// resolves in the runtime's `ActionRegistry` (#83). Called after a
    /// successful `remove_node` — the removal may have unregistered one
    /// or more `Button.on_press` ids (the subtree root's own, plus any
    /// descendant's), and this binding has no cheaper way to learn which
    /// indices those were than to ask the registry directly via
    /// `ActionRegistry::contains`.
    fn sweep_stale_callbacks(&self) {
        let tree = self.tree.borrow();
        let actions = tree.actions();
        let mut callbacks = self.callbacks.borrow_mut();
        for (idx, slot) in callbacks.iter_mut().enumerate() {
            if let Some(cb) = slot {
                if !actions.contains(ActionId::from_raw(idx as u32, cb.generation)) {
                    *slot = None;
                }
            }
        }
    }
}

/// Convenience factory matching the v0.4.x API surface.
#[pyfunction]
fn create_app() -> App {
    App::new()
}

/// Get the mikui version.
#[pyfunction]
fn version() -> &'static str {
    env!("CARGO_PKG_VERSION")
}

/// Run the showcase (Rust-side) — convenience for parity with
/// `mikui::run!`. Sprint 4 keeps this minimal; the real cross-language
/// showcase is tracked in Sprint 6+.
#[pyfunction]
fn run_showcase() -> PyResult<()> {
    match showcase_common::create_showcase_ui() {
        Ok(app) => match app.run() {
            Ok(_) => Ok(()),
            Err(e) => Err(PyErr::new::<pyo3::exceptions::PyRuntimeError, _>(format!(
                "Showcase run failed: {e}"
            ))),
        },
        Err(e) => Err(PyErr::new::<pyo3::exceptions::PyRuntimeError, _>(format!(
            "Failed to create showcase: {e}"
        ))),
    }
}

/// Python module definition.
///
/// `pub` so the embedded-interpreter smoke test (`tests/smoke_py.rs`) can
/// register it via `pyo3::append_to_inittab!` and `import mikui` from a
/// live interpreter. The `maturin develop` cdylib path uses the same
/// `#[pymodule]`-generated entry point.
///
/// The Rust fn (and crate) keep the `mikui_py` name — `mikui` is already
/// taken in this workspace by `crates/mikui` — but the `name` override
/// makes the published Python-facing module plain `mikui` (#561).
#[pymodule(name = "mikui")]
pub fn mikui_py(m: &Bound<'_, PyModule>) -> PyResult<()> {
    m.add_class::<App>()?;
    m.add_class::<PyNodeId>()?;
    m.add_class::<PyActionId>()?;
    m.add_class::<PySelector>()?;
    m.add_function(wrap_pyfunction!(create_app, m)?)?;
    m.add_function(wrap_pyfunction!(version, m)?)?;
    m.add_function(wrap_pyfunction!(run_showcase, m)?)?;

    // Button variant constants
    m.add("BUTTON_PRIMARY", ButtonVariant::Primary.to_ffi())?;
    m.add("BUTTON_SECONDARY", ButtonVariant::Secondary.to_ffi())?;
    m.add("BUTTON_DESTRUCTIVE", ButtonVariant::Destructive.to_ffi())?;
    m.add("BUTTON_OUTLINE", ButtonVariant::Outline.to_ffi())?;
    m.add("BUTTON_GHOST", ButtonVariant::Ghost.to_ffi())?;
    m.add("BUTTON_LINK", ButtonVariant::Link.to_ffi())?;

    // Text variant constants
    m.add("TEXT_BODY", TextVariant::Body.to_ffi())?;
    m.add("TEXT_HEADING_1", TextVariant::Heading1.to_ffi())?;
    m.add("TEXT_HEADING_2", TextVariant::Heading2.to_ffi())?;
    m.add("TEXT_HEADING_3", TextVariant::Heading3.to_ffi())?;
    m.add("TEXT_HEADING_4", TextVariant::Heading4.to_ffi())?;
    m.add("TEXT_CAPTION", TextVariant::Caption.to_ffi())?;
    m.add("TEXT_LABEL", TextVariant::Label.to_ffi())?;
    m.add("TEXT_CODE", TextVariant::Code.to_ffi())?;

    // Image fit constants
    m.add("IMAGE_FIT_CONTAIN", ImageFit::Contain.to_ffi())?;
    m.add("IMAGE_FIT_COVER", ImageFit::Cover.to_ffi())?;

    Ok(())
}
