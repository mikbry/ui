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
use std::ffi::CString;

// `#[pymodule(name = "mikui")] fn mikui_py` expands to a sibling `mod
// mikui_py` holding the `__PYO3_NAME` / `__pyo3_init` glue that
// `append_to_inittab!` needs. From this integration-test crate that module
// lives at `mikui_py::mikui_py`; import it so the macro's
// `mikui_py::__PYO3_NAME` path resolves. The `name` override is what makes
// the *Python-facing* module plain `mikui` despite the Rust item keeping
// the `mikui_py` name (#561).
use mikui_py::mikui_py;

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
    // Must run before the interpreter is first attached: makes
    // `import mikui` resolve to the in-process extension module rather
    // than a wheel on `sys.path`.
    pyo3::append_to_inittab!(mikui_py);

    Python::attach(|py| {
        // Mirrors the README Python example: nested handle-based build,
        // a registered callback, and a fired action — all through the
        // interpreter's attribute/method dispatch onto the PyO3 layer.
        let script = CString::new(
            r#"
import mikui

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

        py.run(script.as_c_str(), None, None)
            .expect("python smoke script failed");
    });
}
