//! Byte-identical JSON snapshot parity between the Rust ergonomic
//! builder and the C handle-based FFI.
//!
//! This is the load-bearing test for Sprint 4 acceptance criterion #2:
//! "Rust builder and C handle APIs produce byte-identical JSON snapshots
//! for equivalent tree constructions."
//!
//! The Codex round-7 PR shipped only a `contains(...)` substring check
//! on the C side, which is **not** byte-equality. Round-8 P1 fix: build
//! the same non-trivial tree two ways, compare the canonical JSON in
//! full.
//!
//! ## Why the snapshots are byte-equal
//!
//! - Both frontends ultimately mutate the same `mikui_runtime::AppTree`
//!   via the same `push_*_unchecked` helpers, in the same order.
//! - `ActionId` allocation is order-dependent. Both frontends register
//!   their action *before* the button that references it, so the id is
//!   `(index=0, generation=0)` in both cases.
//! - `TreeSnapshot::of(...).to_json()` uses serde's derived `Serialize`
//!   impl: field order is declaration order (not BTreeMap-sorted), and
//!   `serde_json::Map` is `BTreeMap`-backed by default so nested JSON
//!   object keys are sorted deterministically.

use std::ffi::{CStr, CString};
use std::os::raw::c_void;
use std::ptr;

use mikui_c::*;
use mikui_runtime::snapshot::TreeSnapshot;
use mikui_runtime::{
    ButtonVariant, ImageFit, ImageFormat, ImageSource, TextVariant, TextureHandle,
};

#[test]
fn text_variant_codes_match_the_published_abi() {
    for (code, (constant, variant)) in [
        (MIKUI_TEXT_BODY, TextVariant::Body),
        (MIKUI_TEXT_HEADING_1, TextVariant::Heading1),
        (MIKUI_TEXT_HEADING_2, TextVariant::Heading2),
        (MIKUI_TEXT_HEADING_3, TextVariant::Heading3),
        (MIKUI_TEXT_CAPTION, TextVariant::Caption),
        (MIKUI_TEXT_LABEL, TextVariant::Label),
        (MIKUI_TEXT_CODE, TextVariant::Code),
        (MIKUI_TEXT_HEADING_4, TextVariant::Heading4),
    ]
    .into_iter()
    .enumerate()
    {
        assert_eq!(constant, code as i32);
        assert_eq!(TextVariant::from_ffi(constant).unwrap(), variant);
    }
}

/// Build the canonical reference tree directly through the runtime API.
/// This is what every binding should produce when the same logical
/// construction is mirrored through its public surface.
fn build_reference_tree_json() -> String {
    let mut tree = mikui_runtime::AppTree::new();
    let root = tree.root();
    let header = tree
        .push_view(root, "flex items-center justify-between")
        .unwrap();
    tree.push_text(header, "Title", TextVariant::Heading1, "text-2xl font-bold")
        .unwrap();
    // Register the action **before** the button so its id is (0, 0) — the
    // FFI side does the same thing, so the snapshotted ids match.
    let action = tree.actions_mut().register_remote();
    tree.push_button(header, "OK", ButtonVariant::Primary, "p-6", Some(action))
        .unwrap();

    let content = tree.push_view(root, "flex-1").unwrap();
    tree.push_text(content, "Body", TextVariant::Body, "text-foreground")
        .unwrap();

    TreeSnapshot::of(&tree).to_json()
}

extern "C" fn noop_callback(_user_data: *mut c_void) {}

/// Build the same tree via the public C FFI surface and return the JSON
/// snapshot.
unsafe fn build_c_tree_json() -> String {
    let app = mikui_app_new();
    assert!(!app.is_null(), "mikui_app_new must succeed");
    let root = mikui_app_root(app);

    let header_class = CString::new("flex items-center justify-between").unwrap();
    let header = mikui_app_view_child(app, root, header_class.as_ptr());

    let title_content = CString::new("Title").unwrap();
    let title_class = CString::new("text-2xl font-bold").unwrap();
    mikui_app_text_child(
        app,
        header,
        title_content.as_ptr(),
        MIKUI_TEXT_HEADING_1,
        title_class.as_ptr(),
    );

    // Register the action before constructing the button — matches the
    // reference tree's ordering so the resulting `ActionId` is `(0, 0)`.
    let action = mikui_app_register_callback(app, Some(noop_callback), ptr::null_mut());

    let ok_label = CString::new("OK").unwrap();
    let ok_class = CString::new("p-6").unwrap();
    mikui_app_button_child(
        app,
        header,
        ok_label.as_ptr(),
        MIKUI_BUTTON_PRIMARY,
        ok_class.as_ptr(),
        action,
    );

    let content_class = CString::new("flex-1").unwrap();
    let content = mikui_app_view_child(app, root, content_class.as_ptr());

    let body_content = CString::new("Body").unwrap();
    let body_class = CString::new("text-foreground").unwrap();
    mikui_app_text_child(
        app,
        content,
        body_content.as_ptr(),
        MIKUI_TEXT_BODY,
        body_class.as_ptr(),
    );

    let json_ptr = mikui_app_snapshot_json(app);
    assert!(!json_ptr.is_null(), "snapshot must succeed");
    let json = CStr::from_ptr(json_ptr).to_str().unwrap().to_string();
    mikui_free_error_message(json_ptr);
    mikui_app_free(app);
    json
}

#[test]
fn c_ffi_and_rust_runtime_produce_byte_identical_snapshots() {
    let rust_json = build_reference_tree_json();
    // SAFETY: every FFI call below runs on this thread and every pointer
    // comes from a `Box::into_raw` we own or a `CString` that outlives the
    // call.
    let c_json = unsafe { build_c_tree_json() };

    // Byte-equality is the load-bearing assertion. `contains(...)` was the
    // Sprint 4 round-7 shortcut Codex round-8 P1 flagged; round-8 fix is
    // this full-string comparison.
    if rust_json != c_json {
        let max = rust_json.len().max(c_json.len());
        let first_diff = (0..max)
            .find(|i| rust_json.as_bytes().get(*i) != c_json.as_bytes().get(*i))
            .unwrap_or(0);
        let start = first_diff.saturating_sub(40);
        let end = (first_diff + 80).min(max);
        panic!(
            "C FFI snapshot diverges from Rust reference at byte {first_diff}:\n\
             rust: …{:?}…\n\
             c   : …{:?}…\n\
             (full rust len={}, c len={})",
            &rust_json[start..end.min(rust_json.len())],
            &c_json[start..end.min(c_json.len())],
            rust_json.len(),
            c_json.len(),
        );
    }
    assert_eq!(rust_json, c_json);
}

/// Cross-binding parity for #83's stale-id rejection: build the same
/// view-under-root shape through the Rust reference API and the C FFI,
/// remove the view through each, then confirm each binding's
/// post-removal lookup rejects the stale id — and that neither panics
/// doing so (round-8's `ffi_guard` would turn a Rust panic into an
/// `MikuiErrorCode::MikuiRuntimeError` instead of unwinding across the
/// `extern "C"` boundary, but there should be no panic to catch here at
/// all).
#[test]
fn remove_node_rejects_a_stale_id_identically_in_rust_and_c() {
    // Rust reference: `AppTree::remove_node` returns the removed node
    // once, then `None` on a repeat call with the same (now-stale) id.
    let mut tree = mikui_runtime::AppTree::new();
    let root = tree.root();
    let view = tree.push_view(root, "").unwrap();
    assert!(tree.remove_node(view).is_some());
    assert!(
        tree.get(view).is_none(),
        "Rust: removed id must no longer resolve"
    );
    assert!(
        tree.remove_node(view).is_none(),
        "Rust: a second remove on the same id must be rejected, not panic"
    );

    // C FFI: `mikui_app_remove_node` mirrors the same contract —
    // `MikuiSuccess` once, `MikuiInvalidParameter` (never a panic) after.
    // SAFETY: single-threaded test; every pointer comes from a
    // `Box::into_raw` we own.
    unsafe {
        let app = mikui_app_new();
        let root = mikui_app_root(app);
        let class = CString::new("").unwrap();
        let view = mikui_app_view_child(app, root, class.as_ptr());
        assert_ne!(view.index, u32::MAX, "mikui_app_view_child must succeed");

        let first = mikui_app_remove_node(app, view);
        assert!(
            matches!(first.code, MikuiErrorCode::MikuiSuccess),
            "C: first remove must succeed"
        );
        let second = mikui_app_remove_node(app, view);
        assert!(
            matches!(second.code, MikuiErrorCode::MikuiInvalidParameter),
            "C: a second remove on the same id must be rejected, not panic"
        );

        mikui_app_free(app);
    }
}

/// Cross-binding invariant for #83: removing a `Button` must stop its
/// `on_press` action from firing, in both Rust and C — each rejects it
/// the way that binding already rejects any stale id (Rust: a silent
/// no-op through `ActionRegistry::fire`; C: `MikuiInvalidParameter` from
/// `mikui_app_fire_action`, never a panic, even though `mikui_app_remove_node`
/// unregistered the action in the *runtime* registry while the C
/// binding's own `callbacks` table — keyed by the same `ActionId` but
/// tracking its own copy of `generation` — is a separate piece of state
/// that has to be told about the removal too).
#[test]
fn removing_a_buttons_node_rejects_its_action_identically_in_rust_and_c() {
    // Rust reference: `ActionRegistry::fire` on the unregistered id is a
    // silent no-op (it returns a default `RuntimeCtx`, never panics) —
    // this is `ActionRegistry::get`'s existing stale-id contract, exercised
    // here through the same remove path `AppTree::remove_node` uses.
    let mut tree = mikui_runtime::AppTree::new();
    let root = tree.root();
    let action = tree.actions_mut().register_local(|ctx| ctx.mark_dirty());
    let button = tree
        .push_button(root, "ok", ButtonVariant::Primary, "", Some(action))
        .unwrap();
    assert!(tree.remove_node(button).is_some());
    assert!(
        !tree.actions().contains(action),
        "Rust: the action must no longer be registered after its button is removed"
    );
    let ctx = tree.actions().fire(action);
    assert!(
        !ctx.is_dirty(),
        "Rust: firing the unregistered id must be a no-op"
    );

    // C FFI: `mikui_app_fire_action` must reject the id with
    // `MikuiInvalidParameter`, not re-invoke the callback.
    // SAFETY: single-threaded test; every pointer comes from a
    // `Box::into_raw` we own.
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

        let removal = mikui_app_remove_node(app, button);
        assert!(matches!(removal.code, MikuiErrorCode::MikuiSuccess));

        let fire = mikui_app_fire_action(app, action);
        assert!(
            matches!(fire.code, MikuiErrorCode::MikuiInvalidParameter),
            "C: firing a removed button's action must be rejected"
        );
        assert_eq!(
            counter.get(),
            0,
            "C: the callback must not run after its node was removed"
        );

        mikui_app_free(app);
    }
}

/// #245: a `disabled` button must snapshot byte-identically whether it's
/// built through the Rust runtime API or the C FFI surface — the same
/// parity gate every other `ButtonProps` field already has to clear.
#[test]
fn disabled_button_produces_byte_identical_snapshots_in_rust_and_c() {
    let rust_json = {
        let mut tree = mikui_runtime::AppTree::new();
        let root = tree.root();
        tree.push_button_with_disabled(root, "Save", ButtonVariant::Primary, "", None, true)
            .unwrap();
        TreeSnapshot::of(&tree).to_json()
    };

    // SAFETY: single-threaded test; every pointer comes from a
    // `Box::into_raw`/`CString` we own and free/drop within this scope.
    let c_json = unsafe {
        let app = mikui_app_new();
        let root = mikui_app_root(app);
        let label = CString::new("Save").unwrap();
        let empty = CString::new("").unwrap();
        let no_callback = MikuiActionId {
            index: u32::MAX,
            generation: u32::MAX,
        };
        mikui_app_button_child_with_disabled(
            app,
            root,
            label.as_ptr(),
            MIKUI_BUTTON_PRIMARY,
            empty.as_ptr(),
            no_callback,
            1,
        );
        let json_ptr = mikui_app_snapshot_json(app);
        assert!(!json_ptr.is_null());
        let json = CStr::from_ptr(json_ptr).to_str().unwrap().to_string();
        mikui_free_error_message(json_ptr);
        mikui_app_free(app);
        json
    };

    assert_eq!(rust_json, c_json);
    assert!(c_json.contains("\"disabled\":true"));
}

/// #339: `mikui_app_scroll_area_child` must snapshot byte-identically to
/// the Rust reference builder, including a child view attached under
/// the scroll area (proving it's a real container, not a leaf).
#[test]
fn scroll_area_child_produces_byte_identical_snapshots_in_rust_and_c() {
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

    // SAFETY: single-threaded test; every pointer comes from a
    // `Box::into_raw` we own or a `CString` that outlives the call.
    let c_json = unsafe {
        let app = mikui_app_new();
        let root = mikui_app_root(app);
        let class = CString::new("flex-1 overflow-y-auto").unwrap();
        let scroll_area = mikui_app_scroll_area_child(app, root, class.as_ptr());
        assert_ne!(
            scroll_area.index,
            u32::MAX,
            "mikui_app_scroll_area_child must succeed"
        );

        let body_content = CString::new("Body").unwrap();
        let empty_class = CString::new("").unwrap();
        mikui_app_text_child(
            app,
            scroll_area,
            body_content.as_ptr(),
            MIKUI_TEXT_BODY,
            empty_class.as_ptr(),
        );

        let json_ptr = mikui_app_snapshot_json(app);
        assert!(!json_ptr.is_null());
        let json = CStr::from_ptr(json_ptr).to_str().unwrap().to_string();
        mikui_free_error_message(json_ptr);
        mikui_app_free(app);
        json
    };

    assert_eq!(rust_json, c_json);
}

/// #592: `mikui_app_text_field_child` must snapshot byte-identically to
/// the Rust reference builder — the same parity gate every other node
/// kind already has to clear, extended to the `TextField` shape the
/// selector-based interaction driver's `set_value`/`set_focus` operate
/// on.
#[test]
fn text_field_child_produces_byte_identical_snapshots_in_rust_and_c() {
    let rust_json = {
        let mut tree = mikui_runtime::AppTree::new();
        let root = tree.root();
        tree.push_text_field(root, "hello", "Email", "", false, false, None)
            .unwrap();
        TreeSnapshot::of(&tree).to_json()
    };

    // SAFETY: single-threaded test; every pointer comes from a
    // `Box::into_raw`/`CString` we own and free/drop within this scope.
    let c_json = unsafe {
        let app = mikui_app_new();
        let root = mikui_app_root(app);
        let value = CString::new("hello").unwrap();
        let placeholder = CString::new("Email").unwrap();
        let empty = CString::new("").unwrap();
        mikui_app_text_field_child(
            app,
            root,
            value.as_ptr(),
            placeholder.as_ptr(),
            empty.as_ptr(),
            0,
            0,
            ptr::null(),
        );
        let json_ptr = mikui_app_snapshot_json(app);
        assert!(!json_ptr.is_null());
        let json = CStr::from_ptr(json_ptr).to_str().unwrap().to_string();
        mikui_free_error_message(json_ptr);
        mikui_app_free(app);
        json
    };

    assert_eq!(rust_json, c_json);
}

/// 2x1 RGBA PNG, hand-assembled (no `png` crate dependency in this
/// crate's test-only code) so a real decode exercises `sniff_format` +
/// `decode_rgba8` end to end rather than skipping straight to the
/// known-good width/height.
const TINY_PNG: &[u8] = &[
    0x89, 0x50, 0x4E, 0x47, 0x0D, 0x0A, 0x1A, 0x0A, 0x00, 0x00, 0x00, 0x0D, 0x49, 0x48, 0x44, 0x52,
    0x00, 0x00, 0x00, 0x02, 0x00, 0x00, 0x00, 0x01, 0x08, 0x06, 0x00, 0x00, 0x00, 0xF4, 0x22, 0x7F,
    0x8A, 0x00, 0x00, 0x00, 0x0E, 0x49, 0x44, 0x41, 0x54, 0x78, 0xDA, 0x63, 0xE0, 0x12, 0x91, 0xFB,
    0x0F, 0xC2, 0x00, 0x08, 0x33, 0x02, 0x77, 0x54, 0x4A, 0xF2, 0x74, 0x00, 0x00, 0x00, 0x00, 0x49,
    0x45, 0x4E, 0x44, 0xAE, 0x42, 0x60, 0x82,
];

/// #320: `mikui_app_image_child_from_bytes` must snapshot byte-identically
/// to the Rust reference builder.
#[test]
fn image_child_from_bytes_produces_byte_identical_snapshots_in_rust_and_c() {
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

    // SAFETY: single-threaded test; every pointer outlives the call.
    let c_json = unsafe {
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
        assert_ne!(
            id.index,
            u32::MAX,
            "mikui_app_image_child_from_bytes must succeed"
        );

        let json_ptr = mikui_app_snapshot_json(app);
        assert!(!json_ptr.is_null());
        let json = CStr::from_ptr(json_ptr).to_str().unwrap().to_string();
        mikui_free_error_message(json_ptr);
        mikui_app_free(app);
        json
    };

    assert_eq!(rust_json, c_json);
}

/// #320: `mikui_app_image_child_from_texture` must snapshot
/// byte-identically to the Rust reference builder.
#[test]
fn image_child_from_texture_produces_byte_identical_snapshots_in_rust_and_c() {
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

    // SAFETY: single-threaded test; every pointer outlives the call.
    let c_json = unsafe {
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
        assert_ne!(
            id.index,
            u32::MAX,
            "mikui_app_image_child_from_texture must succeed"
        );

        let json_ptr = mikui_app_snapshot_json(app);
        assert!(!json_ptr.is_null());
        let json = CStr::from_ptr(json_ptr).to_str().unwrap().to_string();
        mikui_free_error_message(json_ptr);
        mikui_app_free(app);
        json
    };

    assert_eq!(rust_json, c_json);
}

/// #592: the selector-based interaction driver, exercised through the C
/// FFI, must reach the exact same `AppTree` mutations as the Rust
/// reference `mikui_runtime::interact` calls — `mikui_app_resolve`/
/// `_set_value`/`_set_focus` against a `TextField` built through each
/// binding's own surface.
#[test]
fn set_value_and_set_focus_produce_byte_identical_snapshots_in_rust_and_c() {
    let rust_json = {
        let mut tree = mikui_runtime::AppTree::new();
        let root = tree.root();
        let field = tree
            .push_text_field(root, "", "Email", "", false, false, None)
            .unwrap();
        mikui_runtime::interact::set_value(
            &mut tree,
            mikui_runtime::interact::Selector::Placeholder("Email"),
            "hello@example.com",
        )
        .unwrap();
        mikui_runtime::interact::set_focus(&mut tree, mikui_runtime::interact::Selector::Id(field))
            .unwrap();
        TreeSnapshot::of(&tree).to_json()
    };

    // SAFETY: single-threaded test; every pointer comes from a
    // `Box::into_raw`/`CString` we own and free/drop within this scope.
    let c_json = unsafe {
        let app = mikui_app_new();
        let root = mikui_app_root(app);
        let empty = CString::new("").unwrap();
        let placeholder = CString::new("Email").unwrap();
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
        assert_ne!(field, invalid_node_for_test());

        let value = CString::new("hello@example.com").unwrap();
        let selector = MikuiSelector {
            kind: MIKUI_SELECTOR_PLACEHOLDER,
            text: placeholder.as_ptr(),
            id: field,
        };
        let result = mikui_app_set_value(app, selector, value.as_ptr());
        assert!(matches!(result.code, MikuiErrorCode::MikuiSuccess));

        let id_selector = MikuiSelector {
            kind: MIKUI_SELECTOR_ID,
            text: ptr::null(),
            id: field,
        };
        let result = mikui_app_set_focus(app, id_selector);
        assert!(matches!(result.code, MikuiErrorCode::MikuiSuccess));

        let json_ptr = mikui_app_snapshot_json(app);
        assert!(!json_ptr.is_null());
        let json = CStr::from_ptr(json_ptr).to_str().unwrap().to_string();
        mikui_free_error_message(json_ptr);
        mikui_app_free(app);
        json
    };

    assert_eq!(rust_json, c_json);
    assert!(c_json.contains("hello@example.com"));
}

fn invalid_node_for_test() -> MikuiNodeId {
    MikuiNodeId {
        index: u32::MAX,
        generation: u32::MAX,
    }
}

#[test]
fn snapshot_is_deterministic_across_repeated_construction() {
    // Sanity: building the same tree twice must produce the same JSON.
    // Catches non-determinism creeping in (HashMap iteration, timestamp
    // injection, etc.) before it shows up as a parity-test flake.
    let a = build_reference_tree_json();
    let b = build_reference_tree_json();
    assert_eq!(a, b);

    // SAFETY: each call constructs and frees its own MikuiApp.
    let c1 = unsafe { build_c_tree_json() };
    let c2 = unsafe { build_c_tree_json() };
    assert_eq!(c1, c2);
}
