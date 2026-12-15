//! Live Python-interpreter smoke test for the mikui bindings.
//!
//! Where `tests/parity.rs` calls the `App` methods directly from Rust
//! (exercising the method *bodies* but not PyO3's generated Python
//! dispatchers), this test drives the binding the way a real user does:
//! it registers the extension module into an embedded interpreter's
//! inittab, then runs a Python script that `import mikui`, builds a
//! tree, registers a callback, and fires it. This is the end-to-end
//! "the bindings actually work on this interpreter" check the issue #5
//! acceptance criteria ask for.
//!
//! Gated behind `feature = "parity-test"` (enables
//! `pyo3/auto-initialize`, which links a real `libpython` so the test
//! binary can embed an interpreter). The `extension-module` feature is
//! mutually exclusive with that link mode, so callers MUST disable
//! default features:
//!
//! ```text
//! PYO3_PYTHON=$(which python3) cargo test -p mikui-py \
//!   --no-default-features --features "parity-test,console" \
//!   --test smoke_py --locked
//! ```
#![cfg(feature = "parity-test")]

use pyo3::prelude::*;
use pyo3::types::PyDict;
use std::ffi::CString;
use std::sync::Once;

// `#[pymodule(name = "mikui")] fn mikui_py` expands to a sibling `mod
// mikui_py` holding the `__PYO3_NAME` / `__pyo3_init` glue that
// `append_to_inittab!` needs. From this integration-test crate that module
// lives at `mikui_py::mikui_py`; import it so the macro's
// `mikui_py::__PYO3_NAME` path resolves. The `name` override is what makes
// the *Python-facing* module plain `mikui` despite the Rust item keeping
// the `mikui_py` name (#561).
use mikui_py::mikui_py;

/// `pyo3::append_to_inittab!` panics ("called `append_to_inittab` but a
/// Python interpreter is already running") if the interpreter has already
/// started — true from this file's second test onward, once any earlier
/// test's `Python::attach` has run. Guard with `Once` (mirrors
/// `tests/console_dispatch.rs`'s own `ensure_inittab_registered`) so
/// exactly one test actually registers the module, regardless of which
/// one `cargo test`'s thread scheduler happens to run first.
static INIT_INITTAB: Once = Once::new();

fn ensure_inittab_registered() {
    INIT_INITTAB.call_once(|| {
        pyo3::append_to_inittab!(mikui_py);
    });
}

/// Pins `pyproject.toml`'s maturin/PyPI module name to the PyO3
/// `#[pymodule(name = "...")]` override above (#561). Nothing else checks
/// this agreement: `maturin develop`/`maturin build` aren't part of CI, and
/// this test's own `append_to_inittab!` path never reads `pyproject.toml`
/// at all, so a reverted or mistyped `module-name` would otherwise ship a
/// wheel whose binary still exports `PyInit_mikui_py` while every CI job
/// (including this one) stays green — the `PyInit_<name>` mismatch only
/// ever surfaces at real `import mikui` time, which nothing here exercises
/// without this assertion.
///
/// Parses the TOML properly rather than substring-matching the raw text:
/// `module-name = "mikui"` contains `name = "mikui"` as a substring, so a
/// naive `contains("name = \"mikui\"")` check for `[project].name` would
/// still pass even if `[project].name` alone reverted to `"mikui-py"`.
#[test]
fn pyproject_module_name_matches_pymodule_override() {
    let pyproject: toml::Table = include_str!("../pyproject.toml")
        .parse()
        .expect("pyproject.toml must be valid TOML");

    let project_name = pyproject
        .get("project")
        .and_then(|v| v.get("name"))
        .and_then(|v| v.as_str())
        .expect("pyproject.toml must have [project].name");
    assert_eq!(
        project_name, "mikui",
        "pyproject.toml [project].name must stay \"mikui\" to match #[pymodule(name = \"mikui\")] in src/lib.rs"
    );

    let module_name = pyproject
        .get("tool")
        .and_then(|v| v.get("maturin"))
        .and_then(|v| v.get("module-name"))
        .and_then(|v| v.as_str())
        .expect("pyproject.toml must have [tool.maturin].module-name");
    assert_eq!(
        module_name, "mikui",
        "pyproject.toml [tool.maturin].module-name must stay \"mikui\" to match #[pymodule(name = \"mikui\")] in src/lib.rs"
    );
}

#[test]
fn python_interpreter_builds_and_fires_through_bindings() {
    // Makes `import mikui` resolve to the in-process extension module
    // rather than a wheel on `sys.path`.
    ensure_inittab_registered();

    Python::attach(|py| {
        // Mirrors the README Python example: nested handle-based build,
        // a registered callback, and a fired action — all through the
        // interpreter's attribute/method dispatch onto the PyO3 layer.
        let script = CString::new(
            r#"
import mikui

assert [
    mikui.TEXT_BODY, mikui.TEXT_HEADING_1, mikui.TEXT_HEADING_2,
    mikui.TEXT_HEADING_3, mikui.TEXT_CAPTION, mikui.TEXT_LABEL,
    mikui.TEXT_CODE, mikui.TEXT_HEADING_4,
] == list(range(8))

app = mikui.App()
root = app.root()

header = app.view_child(root, "border-b")
app.text_child(header, "Title", mikui.TEXT_HEADING_1, "text-xl")

fired = []
def on_click():
    fired.append(True)

action = app.register_callback(on_click)
button = app.button_child(header, "OK", mikui.BUTTON_PRIMARY, "", action)

# root + header + text + button == 4 live nodes.
assert app.node_count() == 4, f"node_count={app.node_count()}"

# The registered Python callable fires through the Rust action table.
app.fire_action(action)
assert fired == [True], f"callback did not fire: {fired}"

# Removing the button's node unregisters its action too (#83) — through
# the real PyO3 dispatcher, not called directly from Rust the way
# tests/parity.rs exercises it. Firing the now-stale id must raise a
# ValueError, never silently re-invoke the callback.
app.remove_node(button)
assert app.node_count() == 3, f"node_count after removal={app.node_count()}"
try:
    app.fire_action(action)
    raise AssertionError("firing a removed button's action must raise")
except ValueError:
    pass
assert fired == [True], "the callback must not fire again after its node was removed"

# The headline removal use case: a row's own delete button removes
# itself from inside its own callback. `fire_action` must drop its
# callback-table borrow before calling into Python, or this reentrant
# `remove_node` (which sweeps that same table) hits an already-borrowed
# RefCell and raises PanicException instead of completing normally.
row = app.view_child(root, "")
deleted = []
def on_delete():
    app.remove_node(delete_button)
    deleted.append(True)

delete_action = app.register_callback(on_delete)
delete_button = app.button_child(row, "Delete", mikui.BUTTON_DESTRUCTIVE, "", delete_action)
app.fire_action(delete_action)
assert deleted == [True], "the delete callback itself must complete normally"
assert app.node_count() == 4, f"node_count after self-removal={app.node_count()}"

# Module-level conveniences are wired up.
assert mikui.version(), "version() returned empty"

# A snapshot round-trips as JSON for the cross-binding parity gate.
import json
snapshot = json.loads(app.snapshot_json())
assert snapshot, "snapshot_json() produced empty JSON"
"#,
        )
        .expect("script contains no interior NUL");

        let globals = PyDict::new(py);
        py.run(script.as_c_str(), Some(&globals), None)
            .expect("python smoke script failed");
    });
}

/// End-to-end, real-interpreter check of the selector-based interaction
/// driver's Python surface (#592, FFI exposure of #577): `mikui.Selector`'s
/// factories, and `App.resolve`/`press`/`set_value`/`set_focus` dispatched
/// the way a real `import mikui` caller does (through PyO3's generated
/// Python method dispatchers, not called directly from Rust the way
/// `tests/parity.rs` exercises the same methods).
#[test]
fn python_interpreter_drives_a_tree_through_selectors() {
    ensure_inittab_registered();

    Python::attach(|py| {
        let script = CString::new(
            r#"
import mikui

app = mikui.App()
root = app.root()

fired = []
def on_click():
    fired.append(True)

action = app.register_callback(on_click)
button = app.button_child(root, "Save", mikui.BUTTON_PRIMARY, "", action)
field = app.text_field_child(root, "", "Email", "", False, False, None)

# resolve: a selector finds the same node the handle-based build already
# has, without needing that handle.
assert app.resolve(mikui.Selector.label("Save")) == button
assert app.resolve(mikui.Selector.placeholder("Email")) == field
assert app.resolve(mikui.Selector.id(button)) == button
try:
    app.resolve(mikui.Selector.label("Nope"))
    raise AssertionError("resolve must raise when nothing matches")
except ValueError:
    pass

# press: fires the real registered Python callback via its label, not
# the ActionId `fire_action` already takes.
app.press(mikui.Selector.label("Save"))
assert fired == [True], f"press did not fire the callback: {fired}"

# set_value / set_focus: drive the text field by its placeholder.
app.set_value(mikui.Selector.placeholder("Email"), "hello@example.com")
import json
snapshot = json.loads(app.snapshot_json())
assert "hello@example.com" in json.dumps(snapshot)

app.set_focus(mikui.Selector.placeholder("Email"))

# A disabled button rejects press with a ValueError naming why.
disabled = app.button_child(root, "Cancel", mikui.BUTTON_SECONDARY, "", None, True)
try:
    app.press(mikui.Selector.label("Cancel"))
    raise AssertionError("press must raise for a disabled button")
except ValueError as e:
    assert "disabled" in str(e)

# The headline removal use case, through `press` instead of `fire_action`
# (see the sibling `fire_action` version in the test above): a row's own
# delete button removes itself from inside its own callback, fired by
# selector rather than by its own ActionId. `App::press` must drop its
# callback-table borrow before calling into Python, or this reentrant
# `remove_node` hits an already-borrowed RefCell and raises
# PanicException instead of completing normally.
row = app.view_child(root, "")
deleted = []
def on_delete():
    app.remove_node(delete_button)
    deleted.append(True)

delete_action = app.register_callback(on_delete)
delete_button = app.button_child(row, "Delete", mikui.BUTTON_DESTRUCTIVE, "", delete_action)
app.press(mikui.Selector.label("Delete"))
assert deleted == [True], "the delete callback itself must complete normally"
try:
    app.resolve(mikui.Selector.id(delete_button))
    raise AssertionError("the button must actually be gone after the reentrant removal")
except ValueError:
    pass
"#,
        )
        .expect("script contains no interior NUL");

        let globals = PyDict::new(py);
        py.run(script.as_c_str(), Some(&globals), None)
            .expect("python selector smoke script failed");
    });
}

/// End-to-end, real-interpreter check of the `Image` FFI constructors
/// (#320): unlike `tests/parity.rs` (which calls `App::image_child_from_
/// bytes`/`_from_texture` directly from Rust), this drives them through a
/// real Python `bytes` object — the one marshalling path no Rust-side
/// test can exercise, since PyO3's `&[u8]` extraction only runs when a
/// genuine Python object crosses the boundary — and through the
/// `mikui.IMAGE_FIT_*` module constants a real caller would import.
#[test]
fn python_interpreter_builds_images_from_bytes_and_from_a_texture() {
    ensure_inittab_registered();

    Python::attach(|py| {
        let script = CString::new(
            r#"
import base64
import mikui

app = mikui.App()
root = app.root()

# A 2x1 RGBA PNG, base64-encoded — decoded here into a real Python
# `bytes` object, the same way a caller loading a file would end up
# with one, so the FFI boundary actually marshals Python bytes rather
# than a Rust-side Vec<u8> built directly.
png_bytes = base64.b64decode(
    "iVBORw0KGgoAAAANSUhEUgAAAAIAAAABCAYAAAD0In+KAAAADklEQVR42mPgEpH7D8IACDMCd1RK8nQAAAAASUVORK5CYII="
)

image = app.image_child_from_bytes(root, png_bytes, mikui.IMAGE_FIT_COVER, "rounded-lg")
assert image is not None

texture_image = app.image_child_from_texture(root, 42, 64, 32, mikui.IMAGE_FIT_CONTAIN)
assert texture_image is not None

dumped = app.snapshot_json()
# Decoded from the 2x1 PNG above, not caller-supplied.
assert '"width":2' in dumped and '"height":1' in dumped
assert '"fit":"cover"' in dumped
# Caller-supplied, since a texture handle carries no intrinsic size.
assert '"width":64' in dumped and '"height":32' in dumped
assert '"fit":"contain"' in dumped

# Undecodable bytes must raise ValueError, never a PanicException.
try:
    app.image_child_from_bytes(root, b"not an image", mikui.IMAGE_FIT_CONTAIN)
    raise AssertionError("undecodable bytes must raise")
except ValueError:
    pass
"#,
        )
        .expect("script contains no interior NUL");

        let globals = PyDict::new(py);
        py.run(script.as_c_str(), Some(&globals), None)
            .expect("python image smoke script failed");
    });
}
