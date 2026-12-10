//! #594 regression: a Python callback registered via `App::register_callback`
//! must fire through *real* console dispatch (`AppTree::fire_action`), not
//! only through the `fire_action` test-harness bypass — and a reentrant
//! callback must see the live tree, not the empty placeholder
//! `run_console`'s tree-move leaves behind.
//!
//! Mirrors `mikui-c`'s own two #562 regression tests
//! (`remote_console_hook_routes_fire_action_to_the_foreign_callback` and
//! `remote_console_hook_gives_a_reentrant_callback_the_live_tree_not_the_empty_placeholder`
//! in `crates/c/src/lib.rs`), adapted to mikui-py's handle-based API.
//! `App::build_console_core` drives the exact sequence `run_console` runs
//! before its blocking `console.run()` loop (install the hook, then move
//! the real tree out, leaving the empty placeholder behind) without needing
//! a real terminal.
//!
//! Needs a live Python interpreter to construct a `Py<PyAny>` callback, so
//! this is gated behind `feature = "parity-test"` like `tests/smoke_py.rs`.
//! `build_console_core` only exists under `feature = "console"` (it's the
//! default, but `--no-default-features` callers must still opt back in),
//! so this file is gated on both:
//!
//! ```text
//! PYO3_PYTHON=$(which python3) cargo test -p mikui-py \
//!   --no-default-features --features "parity-test,console" \
//!   --test console_dispatch --locked
//! ```
#![cfg(all(feature = "parity-test", feature = "console"))]

use mikui_py::mikui_py;
use pyo3::prelude::*;
use pyo3::types::PyDict;
use std::ffi::CString;
use std::sync::Once;

/// `pyo3::append_to_inittab!` panics ("called `append_to_inittab` but a
/// Python interpreter is already running") if the interpreter has already
/// started — which it has, process-wide, after any earlier `Python::attach`
/// call. `cargo test` runs the functions in this file on separate threads
/// of the same process, so each test calling `append_to_inittab!`
/// unconditionally only worked by the accident of both racing to append
/// before either one's `Python::attach` started the interpreter. Guard with
/// `Once` so exactly one of them actually registers the module, regardless
/// of ordering.
static INIT_INITTAB: Once = Once::new();

fn ensure_inittab_registered() {
    INIT_INITTAB.call_once(|| {
        pyo3::append_to_inittab!(mikui_py);
    });
}

#[test]
fn remote_console_hook_routes_fire_action_to_the_python_callback() {
    // Before #594's fix, `ActionRegistry::fire` silently no-opped for a
    // remote (Python-registered) action id — a registered callback only
    // ever ran via the explicit `fire_action` test-harness bypass, never
    // through real interactive console dispatch (`AppTree::fire_action`,
    // the exact call `mikui_console::high_level`'s `activate_selected`
    // makes on a real Enter/Space).
    ensure_inittab_registered();
    Python::attach(|py| {
        let globals = PyDict::new(py);
        let script = CString::new(
            r#"
import mikui

app = mikui.App()
root = app.root()
header = app.view_child(root, "border-b")

fired = []
def on_click():
    fired.append(True)

action = app.register_callback(on_click)
button = app.button_child(header, "OK", mikui.BUTTON_PRIMARY, "", action)
"#,
        )
        .unwrap();
        py.run(script.as_c_str(), Some(&globals), None)
            .expect("setup script failed");

        let app_obj = globals.get_item("app").unwrap().unwrap();
        let app_ref: PyRef<::mikui_py::App> = app_obj.extract().unwrap();
        let action: ::mikui_py::PyActionId = globals
            .get_item("action")
            .unwrap()
            .unwrap()
            .extract()
            .unwrap();

        // `build_console_core` runs the exact production sequence
        // `run_console` does before its blocking loop: install the
        // remote hook, then move the real tree into a fresh
        // `mikui_core::components::Mikui`.
        let mut core = app_ref.build_console_core();

        // The console's own dispatch path — fire through the MOVED
        // tree's `fire_action`, exactly like `activate_selected` does on
        // a real Enter/Space.
        core.tree_mut().fire_action(action.into());

        let fired: Vec<bool> = globals
            .get_item("fired")
            .unwrap()
            .unwrap()
            .extract()
            .unwrap();
        assert_eq!(
            fired,
            vec![true],
            "AppTree::fire_action must route a live remote action to the \
             installed hook, which must in turn invoke the Python callback"
        );
    });
}

#[test]
fn remote_console_hook_gives_a_reentrant_callback_the_live_tree_not_the_empty_placeholder() {
    // #562-follow-up-shaped regression, reproduced for mikui-py: pressing
    // Enter on a button whose callback removes itself (the delete-row
    // pattern) must see the real tree through `app.snapshot_json()` /
    // `app.remove_node`, not the empty `AppTree::new()` placeholder
    // `run_console`'s tree-move leaves behind in `self.tree` for the
    // callback's own duration — and the console's own tree (what
    // `core.tree_mut()` still points at after `fire_action` returns) must
    // keep whatever the callback did, via the hook's swap-back.
    ensure_inittab_registered();
    Python::attach(|py| {
        let globals = PyDict::new(py);
        let script = CString::new(
            r#"
import mikui
import json

app = mikui.App()
root = app.root()
# A sibling the callback never touches — proves the console's own tree
# keeps pre-existing content across the hook's swap-in/swap-out, not just
# whatever the callback itself wrote.
keep_text = app.text_child(root, "keep me", mikui.TEXT_BODY, "")

observed = {
    "saw_live_snapshot": False,
    "nested_view": None,
    "nested_text": None,
    "nested_action": None,
    "removed": False,
}

def on_delete():
    snapshot = json.loads(app.snapshot_json())
    observed["saw_live_snapshot"] = "delete me" in json.dumps(snapshot)

    view = app.view_child(button, "")
    observed["nested_view"] = view
    text = app.text_child(view, "built reentrantly", mikui.TEXT_BODY, "")
    observed["nested_text"] = text

    def nested_cb():
        pass
    observed["nested_action"] = app.register_callback(nested_cb)

    app.remove_node(button)
    observed["removed"] = True

delete_action = app.register_callback(on_delete)
button = app.button_child(root, "delete me", mikui.BUTTON_PRIMARY, "", delete_action)
"#,
        )
        .unwrap();
        py.run(script.as_c_str(), Some(&globals), None)
            .expect("setup script failed");

        let app_obj = globals.get_item("app").unwrap().unwrap();
        let app_ref: PyRef<::mikui_py::App> = app_obj.extract().unwrap();
        let action: ::mikui_py::PyActionId = globals
            .get_item("delete_action")
            .unwrap()
            .unwrap()
            .extract()
            .unwrap();

        // Mirrors exactly what `run_console` does before its blocking
        // loop: install the hook, then move the real tree out, leaving
        // the empty placeholder behind — the state a callback sees
        // throughout a real console session.
        let mut core = app_ref.build_console_core();

        // The console's own dispatch: fire through the MOVED tree's
        // `fire_action`, exactly like `activate_selected`, while
        // `app`'s own tree handle is the empty placeholder.
        core.tree_mut().fire_action(action.into());

        let observed = globals.get_item("observed").unwrap().unwrap();
        let get_bool = |key: &str| -> bool { observed.get_item(key).unwrap().extract().unwrap() };
        let get_opt = |key: &str| -> bool { !observed.get_item(key).unwrap().is_none() };

        assert!(
            get_bool("saw_live_snapshot"),
            "the callback's own snapshot must see the live tree, not an \
             empty placeholder"
        );
        assert!(
            get_opt("nested_view"),
            "a reentrant view_child from inside the callback must succeed"
        );
        assert!(
            get_opt("nested_text"),
            "a reentrant text_child from inside the callback must succeed"
        );
        assert!(
            get_opt("nested_action"),
            "a reentrant register_callback from inside the callback must succeed"
        );
        assert!(
            get_bool("removed"),
            "a reentrant remove_node on the callback's own button must \
             succeed against the live tree, not fail against the empty \
             placeholder"
        );

        // Swap-back: the console's OWN tree (not the binding's emptied
        // `self.tree`) must end up with whatever the callback changed,
        // and must keep what it didn't touch.
        let snapshot_json = mikui_runtime::snapshot::TreeSnapshot::of(core.tree_mut()).to_json();
        assert!(
            snapshot_json.contains("keep me"),
            "the console's own tree must keep a sibling node the callback \
             never touched across the hook's swap-in/swap-out"
        );
        assert!(
            !snapshot_json.contains("delete me"),
            "the console's own tree must reflect the callback's own \
             removal of its button, not just this binding's internal \
             bookkeeping"
        );

        let nested_action: ::mikui_py::PyActionId = observed
            .get_item("nested_action")
            .unwrap()
            .extract()
            .unwrap();
        assert!(
            core.tree_mut().actions().contains(nested_action.into()),
            "a reentrant register_callback must land in the console's own \
             ActionRegistry, the one real dispatch will consult next time"
        );

        // `self.tree` (the binding's own handle) must be back to the
        // empty placeholder `build_console_core`'s move left behind —
        // confirms the swap-back didn't leave the live tree stuck there.
        assert_eq!(
            app_ref.node_count(),
            1,
            "the binding's own tree handle must be the empty placeholder \
             (root only) again once the hook returns"
        );
    });
}
