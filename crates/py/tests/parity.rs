//! Byte-identical JSON snapshot parity between the Rust reference and
//! the Python handle-based API.
//!
//! Gated behind `feature = "parity-test"` which enables
//! `pyo3/auto-initialize`. That feature switches PyO3 from "loaded by
//! Python" mode (where libpython provides symbols at runtime) to
//! "embeds Python" mode (where `pyo3-build-config` emits real
//! `-l python3.X` linker flags). The test binary then links against
//! whatever interpreter `PYO3_PYTHON` (or auto-discovery from `PATH`)
//! resolves to.
//!
//! Run with `PYO3_PYTHON=$(which python3) cargo test -p mikui-py
//! --features parity-test --test parity --locked`.
#![cfg(feature = "parity-test")]

//!
//! Sprint 4 acceptance criterion #2 (byte-identical Rust/C/Py snapshots)
//! is asserted here for the Python frontend. The test exercises the
//! same `App::view_child` / `App::text_child` / `App::button_child`
//! methods Python callers invoke — PyO3's `#[pymethods]` macro generates
//! a Python dispatcher around regular Rust methods, so calling them
//! directly from Rust exercises the exact same code path.
//!
//! For the action id, the test uses
//! [`mikui_py::App::register_remote_action_for_test`] (a non-`#[pymethods]`
//! helper) because constructing a `Py<PyAny>` needs a live Python
//! interpreter, which `cargo test` does not provide. The runtime side
//! of the registration is identical between this helper and the real
//! `App::register_callback`, so the snapshot byte-equality property
//! still holds.

use mikui_py::{App, PyNodeId, PySelector};
use mikui_runtime::snapshot::TreeSnapshot;
use mikui_runtime::{
    AppTree, ButtonVariant, ImageFit, ImageFormat, ImageSource, NodeKind, TextFieldKind,
    TextVariant, TextureHandle,
};
use pyo3::prelude::*;

fn build_reference_tree_json() -> String {
    let mut tree = mikui_runtime::AppTree::new();
    let root = tree.root();
    let header = tree
        .push_view(root, "flex items-center justify-between")
        .unwrap();
    tree.push_text(header, "Title", TextVariant::Heading1, "text-2xl font-bold")
        .unwrap();
    let action = tree.actions_mut().register_remote();
    tree.push_button(header, "OK", ButtonVariant::Primary, "p-6", Some(action))
        .unwrap();

    let content = tree.push_view(root, "flex-1").unwrap();
    tree.push_text(content, "Body", TextVariant::Body, "text-foreground")
        .unwrap();

    TreeSnapshot::of(&tree).to_json()
}

fn build_py_tree_json() -> String {
    let app = App::new_for_test();
    let root: PyNodeId = app.root();

    let header = app
        .view_child(root, "flex items-center justify-between")
        .unwrap();
    app.text_child(
        header,
        "Title",
        TextVariant::Heading1.to_ffi(),
        "text-2xl font-bold",
    )
    .unwrap();
    let action = app.register_remote_action_for_test();
    app.button_child(
        header,
        "OK",
        ButtonVariant::Primary.to_ffi(),
        "p-6",
        Some(action),
        false,
    )
    .unwrap();

    let content = app.view_child(root, "flex-1").unwrap();
    app.text_child(
        content,
        "Body",
        TextVariant::Body.to_ffi(),
        "text-foreground",
    )
    .unwrap();

    app.snapshot_json()
}

#[test]
fn py_app_and_rust_runtime_produce_byte_identical_snapshots() {
    let rust_json = build_reference_tree_json();
    let py_json = build_py_tree_json();
    if rust_json != py_json {
        let max = rust_json.len().max(py_json.len());
        let first_diff = (0..max)
            .find(|i| rust_json.as_bytes().get(*i) != py_json.as_bytes().get(*i))
            .unwrap_or(0);
        let start = first_diff.saturating_sub(40);
        let end = (first_diff + 80).min(max);
        panic!(
            "Py snapshot diverges from Rust reference at byte {first_diff}:\n\
             rust: …{:?}…\n\
             py  : …{:?}…",
            &rust_json[start..end.min(rust_json.len())],
            &py_json[start..end.min(py_json.len())],
        );
    }
    assert_eq!(rust_json, py_json);
}

/// #245: a `disabled` button must snapshot byte-identically whether it's
/// built through the Rust runtime API or the Python-shaped `App` surface.
#[test]
fn disabled_button_produces_byte_identical_snapshots_in_rust_and_py() {
    let rust_json = {
        let mut tree = mikui_runtime::AppTree::new();
        let root = tree.root();
        tree.push_button_with_disabled(root, "Save", ButtonVariant::Primary, "", None, true)
            .unwrap();
        TreeSnapshot::of(&tree).to_json()
    };

    let app = App::new_for_test();
    let root = app.root();
    app.button_child(
        root,
        "Save",
        ButtonVariant::Primary.to_ffi(),
        "",
        None,
        true,
    )
    .unwrap();
    let py_json = app.snapshot_json();

    assert_eq!(rust_json, py_json);
    assert!(py_json.contains("\"disabled\":true"));
}

/// #339: `App::scroll_area_child` must snapshot byte-identically to the
/// Rust reference builder, including a child attached under the scroll
/// area (proving it's a real container, not a leaf).
#[test]
fn scroll_area_child_produces_byte_identical_snapshots_in_rust_and_py() {
    let rust_json = {
        let mut tree = mikui_runtime::AppTree::new();
        let root = tree.root();
        let scroll_area = tree
            .push_scroll_area(root, "flex-1 overflow-y-auto")
            .unwrap();
        tree.push_text(scroll_area, "Body", TextVariant::Body, "")
            .unwrap();
        TreeSnapshot::of(&tree).to_json()
    };

    let app = App::new_for_test();
    let root = app.root();
    let scroll_area = app
        .scroll_area_child(root, "flex-1 overflow-y-auto")
        .unwrap();
    app.text_child(scroll_area, "Body", TextVariant::Body.to_ffi(), "")
        .unwrap();
    let py_json = app.snapshot_json();

    assert_eq!(rust_json, py_json);
}

#[test]
fn remove_node_detaches_the_node_and_rejects_the_stale_id_afterward() {
    // Cross-binding parity for #83: `App::remove_node` mirrors
    // `AppTree::remove_node` and `mikui_app_remove_node`'s contract —
    // success once, a typed error (never a panic) on a repeat call with
    // the same now-stale id.
    let app = App::new_for_test();
    let root = app.root();
    let view = app.view_child(root, "").unwrap();

    assert!(app.remove_node(view).is_ok());

    let second = app.remove_node(view);
    assert!(second.is_err(), "a second remove on the same id must fail");
    let err_text = second.unwrap_err().to_string();
    assert!(
        err_text.contains("stale") || err_text.contains("missing") || err_text.contains("root"),
        "expected stale/missing/root in error message, got: {err_text}"
    );
}

#[test]
fn removing_a_buttons_node_stops_its_action_from_firing() {
    // `register_remote_action_for_test` never populates `App`'s own
    // `callbacks` table (it can't — building a `Py<PyAny>` needs a live
    // interpreter), so `fire_action` would reject this id as "unknown"
    // regardless of removal. The real end-to-end regression coverage
    // (a registered Python callable that actually would have fired) is
    // `smoke_py.rs`'s live-interpreter script; this test only pins the
    // `App::remove_node` + `fire_action` contract at the Rust level.
    let app = App::new_for_test();
    let root = app.root();
    let action = app.register_remote_action_for_test();
    let button = app
        .button_child(
            root,
            "ok",
            ButtonVariant::Primary.to_ffi(),
            "",
            Some(action),
            false,
        )
        .unwrap();

    assert!(app.remove_node(button).is_ok());

    pyo3::Python::attach(|py| {
        let fire = app.fire_action(py, action);
        assert!(
            fire.is_err(),
            "firing a removed button's action must be rejected"
        );
    });
}

#[test]
fn remove_node_on_the_root_raises_python_value_error() {
    let app = App::new_for_test();
    let root = app.root();
    assert!(
        app.remove_node(root).is_err(),
        "the root has no parent to detach from and must be protected"
    );
}

#[test]
fn stale_parent_raises_python_value_error() {
    // P1 #3 regression: a fabricated parent must surface as PyValueError,
    // not as a panic across the PyO3 boundary.
    let app = App::new_for_test();
    let stale = PyNodeId {
        index: u32::MAX,
        generation: u32::MAX,
    };
    let result = app.view_child(stale, "");
    assert!(result.is_err(), "stale parent must produce an error");
    let err_text = result.unwrap_err().to_string();
    assert!(
        err_text.contains("stale") || err_text.contains("invalid"),
        "expected stale/invalid in error message, got: {err_text}"
    );
}

#[test]
fn scroll_area_child_stale_parent_raises_python_value_error() {
    // Same guard as `stale_parent_raises_python_value_error`, exercised
    // through `scroll_area_child` (#339).
    let app = App::new_for_test();
    let stale = PyNodeId {
        index: u32::MAX,
        generation: u32::MAX,
    };
    let result = app.scroll_area_child(stale, "");
    assert!(result.is_err(), "stale parent must produce an error");
    let err_text = result.unwrap_err().to_string();
    assert!(
        err_text.contains("stale") || err_text.contains("invalid"),
        "expected stale/invalid in error message, got: {err_text}"
    );
}

#[test]
fn text_field_child_stale_parent_raises_python_value_error() {
    // Same guard as `scroll_area_child_stale_parent_raises_python_value_error`,
    // exercised through `text_field_child` (#592).
    let app = App::new_for_test();
    let stale = PyNodeId {
        index: u32::MAX,
        generation: u32::MAX,
    };
    let result = app.text_field_child(stale, "", "", "", false, false, None);
    assert!(result.is_err(), "stale parent must produce an error");
    let err_text = result.unwrap_err().to_string();
    assert!(
        err_text.contains("stale") || err_text.contains("invalid"),
        "expected stale/invalid in error message, got: {err_text}"
    );
}

/// #592: `App::text_field_child` must snapshot byte-identically to the
/// Rust reference builder (mirrors `disabled_button_produces_byte_identical_
/// snapshots_in_rust_and_py` for the `TextField` node kind).
#[test]
fn text_field_child_produces_byte_identical_snapshots_in_rust_and_py() {
    let rust_json = {
        let mut tree = mikui_runtime::AppTree::new();
        let root = tree.root();
        tree.push_text_field(root, "hello", "Email", "", false, false, None)
            .unwrap();
        TreeSnapshot::of(&tree).to_json()
    };

    let app = App::new_for_test();
    let root = app.root();
    app.text_field_child(root, "hello", "Email", "", false, false, None)
        .unwrap();
    let py_json = app.snapshot_json();

    assert_eq!(rust_json, py_json);
}

/// #592: `App::resolve` finds a node by label without needing the
/// `PyNodeId` handle this test already has in scope — the Python-facing
/// mirror of `mikui_runtime::interact::resolve`.
#[test]
fn resolve_finds_a_button_by_label() {
    let app = App::new_for_test();
    let root = app.root();
    let button = app
        .button_child(
            root,
            "Save",
            ButtonVariant::Primary.to_ffi(),
            "",
            None,
            false,
        )
        .unwrap();

    let resolved = app.resolve(&PySelector::label("Save")).unwrap();
    assert_eq!(resolved, button);
}

#[test]
fn resolve_raises_python_value_error_when_nothing_matches() {
    let app = App::new_for_test();
    let err = app.resolve(&PySelector::label("Nope")).unwrap_err();
    assert!(err.to_string().contains("no live node matched"));
}

/// 2x1 RGBA PNG, hand-assembled (no `png` crate dependency needed for
/// test-only code here — mirrors `mikui-c`'s own test fixture).
const TINY_PNG: &[u8] = &[
    0x89, 0x50, 0x4E, 0x47, 0x0D, 0x0A, 0x1A, 0x0A, 0x00, 0x00, 0x00, 0x0D, 0x49, 0x48, 0x44, 0x52,
    0x00, 0x00, 0x00, 0x02, 0x00, 0x00, 0x00, 0x01, 0x08, 0x06, 0x00, 0x00, 0x00, 0xF4, 0x22, 0x7F,
    0x8A, 0x00, 0x00, 0x00, 0x0E, 0x49, 0x44, 0x41, 0x54, 0x78, 0xDA, 0x63, 0xE0, 0x12, 0x91, 0xFB,
    0x0F, 0xC2, 0x00, 0x08, 0x33, 0x02, 0x77, 0x54, 0x4A, 0xF2, 0x74, 0x00, 0x00, 0x00, 0x00, 0x49,
    0x45, 0x4E, 0x44, 0xAE, 0x42, 0x60, 0x82,
];

/// #320: `App::image_child_from_bytes` must snapshot byte-identically to
/// the Rust reference builder.
#[test]
fn image_child_from_bytes_produces_byte_identical_snapshots_in_rust_and_py() {
    let rust_json = {
        let mut tree = mikui_runtime::AppTree::new();
        let root = tree.root();
        tree.push_image(
            root,
            ImageSource::Encoded {
                format: ImageFormat::Png,
                bytes: TINY_PNG.to_vec(),
            },
            ImageFit::Cover,
            2,
            1,
            "rounded-lg",
        )
        .unwrap();
        TreeSnapshot::of(&tree).to_json()
    };

    let app = App::new_for_test();
    let root = app.root();
    app.image_child_from_bytes(root, TINY_PNG, ImageFit::Cover.to_ffi(), "rounded-lg")
        .unwrap();
    let py_json = app.snapshot_json();

    assert_eq!(rust_json, py_json);
}

/// #320: `App::image_child_from_texture` must snapshot byte-identically to
/// the Rust reference builder.
#[test]
fn image_child_from_texture_produces_byte_identical_snapshots_in_rust_and_py() {
    let rust_json = {
        let mut tree = mikui_runtime::AppTree::new();
        let root = tree.root();
        tree.push_image(
            root,
            ImageSource::Texture(TextureHandle(42)),
            ImageFit::Contain,
            64,
            32,
            "",
        )
        .unwrap();
        TreeSnapshot::of(&tree).to_json()
    };

    let app = App::new_for_test();
    let root = app.root();
    app.image_child_from_texture(root, 42, 64, 32, ImageFit::Contain.to_ffi(), "")
        .unwrap();
    let py_json = app.snapshot_json();

    assert_eq!(rust_json, py_json);
}

#[test]
fn image_child_from_bytes_rejects_undecodable_bytes() {
    let app = App::new_for_test();
    let root = app.root();
    let err = app
        .image_child_from_bytes(root, b"not an image", ImageFit::Contain.to_ffi(), "")
        .unwrap_err();
    assert!(!err.to_string().is_empty());
}

#[test]
fn image_child_from_bytes_stale_parent_raises_python_value_error() {
    let app = App::new_for_test();
    let stale = PyNodeId {
        index: u32::MAX,
        generation: u32::MAX,
    };
    let result = app.image_child_from_bytes(stale, TINY_PNG, ImageFit::Contain.to_ffi(), "");
    assert!(result.is_err(), "stale parent must produce an error");
    let err_text = result.unwrap_err().to_string();
    assert!(
        err_text.contains("stale") || err_text.contains("invalid"),
        "expected stale/invalid in error message, got: {err_text}"
    );
}

#[test]
fn image_child_from_texture_stale_parent_raises_python_value_error() {
    let app = App::new_for_test();
    let stale = PyNodeId {
        index: u32::MAX,
        generation: u32::MAX,
    };
    let result = app.image_child_from_texture(stale, 1, 1, 1, ImageFit::Contain.to_ffi(), "");
    assert!(result.is_err(), "stale parent must produce an error");
    let err_text = result.unwrap_err().to_string();
    assert!(
        err_text.contains("stale") || err_text.contains("invalid"),
        "expected stale/invalid in error message, got: {err_text}"
    );
}

/// #592: `App::set_value`/`App::set_focus` drive a `TextField` by
/// selector — the Python-facing mirror of `mikui_runtime::interact::
/// set_value`/`set_focus`.
#[test]
fn set_value_and_set_focus_drive_the_field_found_by_placeholder() {
    let app = App::new_for_test();
    let root = app.root();
    let field = app
        .text_field_child(root, "", "Email", "", false, false, None)
        .unwrap();

    app.set_value(&PySelector::placeholder("Email"), "hello@example.com")
        .unwrap();
    let json = app.snapshot_json();
    assert!(json.contains("hello@example.com"));

    assert_eq!(app.focused_text_field_for_test(), None);
    app.set_focus(&PySelector::placeholder("Email")).unwrap();
    assert_eq!(app.focused_text_field_for_test(), Some(field));
}

#[test]
fn set_value_rejects_a_selector_resolving_to_a_non_text_field() {
    let app = App::new_for_test();
    let root = app.root();
    app.button_child(
        root,
        "Save",
        ButtonVariant::Primary.to_ffi(),
        "",
        None,
        false,
    )
    .unwrap();

    let err = app.set_value(&PySelector::label("Save"), "x").unwrap_err();
    assert!(err.to_string().contains("not a text_field"));
}

/// #592: `App::press` must finish dispatch through the Python callback
/// table, not just `mikui_runtime::interact::press`'s local-registry
/// `fire` (a no-op for every button this binding builds — see
/// `press`'s own doc on `mikui_py::App`).
#[test]
fn press_fires_the_registered_python_callback() {
    pyo3::Python::attach(|py| {
        let app = App::new_for_test();
        let root = app.root();

        let globals = pyo3::types::PyDict::new(py);
        let script = std::ffi::CString::new(
            r#"
fired = []
def on_click():
    fired.append(True)
"#,
        )
        .unwrap();
        py.run(script.as_c_str(), Some(&globals), None).unwrap();
        let on_click = globals.get_item("on_click").unwrap().unwrap().unbind();

        let action = app.register_callback(on_click);
        app.button_child(
            root,
            "Save",
            ButtonVariant::Primary.to_ffi(),
            "",
            Some(action),
            false,
        )
        .unwrap();

        app.press(py, &PySelector::label("Save")).unwrap();

        let fired: Vec<bool> = globals
            .get_item("fired")
            .unwrap()
            .unwrap()
            .extract()
            .unwrap();
        assert_eq!(fired, vec![true]);
    });
}

#[test]
fn press_raises_python_value_error_on_a_disabled_button() {
    let app = App::new_for_test();
    let root = app.root();
    app.button_child(
        root,
        "Cancel",
        ButtonVariant::Secondary.to_ffi(),
        "",
        None,
        true,
    )
    .unwrap();

    pyo3::Python::attach(|py| {
        let err = app.press(py, &PySelector::label("Cancel")).unwrap_err();
        assert!(err.to_string().contains("disabled"));
    });
}

#[test]
fn a_password_field_is_masked_in_the_snapshot_json() {
    let secret = "pä日ss-Zq9";
    let app = App::new_for_test();
    let field = app
        .text_field_child(app.root(), "", "Password", "", false, false, None)
        .unwrap();
    app.set_password_for_test(field, secret, 7, Some(9));

    let mut tree = AppTree::new();
    let root = tree.root();
    let id = tree
        .push_text_field(root, "", "Password", "", false, false, None)
        .unwrap();
    let Some(NodeKind::TextField(props)) = tree.get_mut(id).map(|node| &mut node.kind) else {
        panic!("not a text field");
    };
    props.kind = TextFieldKind::Password;
    tree.set_text_field_value(id, secret, 7, Some(9));

    let json = app.snapshot_json();
    for part in ["pä", "日", "Zq9"] {
        assert!(!json.contains(part), "{part:?} is in {json}");
    }
    assert!(json.contains(r#""field_kind":"password""#));
    assert_eq!(json, TreeSnapshot::of(&tree).to_json());
}
