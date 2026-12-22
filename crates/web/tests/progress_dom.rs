#![cfg(target_arch = "wasm32")]
//! Ordinary progress semantics survive insertion and delayed updates in Chrome.
use mikui_core::components::Progress;
use mikui_runtime::AccessSemantics;
use mikui_web::{document, DomUpdateError, Mikui};
use std::time::Duration;
use wasm_bindgen::JsCast;
use wasm_bindgen_futures::JsFuture;
use wasm_bindgen_test::*;
use web_sys::{Element, HtmlElement};

wasm_bindgen_test_configure!(run_in_browser);

#[wasm_bindgen_test]
fn inserted_composed_progress_retains_static_semantics_and_appearance() {
    let host = document().create_element("div").unwrap();
    host.set_id("app");
    document().body().unwrap().append_child(&host).unwrap();
    let progress = || {
        Progress::new("Export")
            .value(12.)
            .composed()
            .label("Export")
            .show_value(true)
    };
    let mount = Mikui::new().unwrap().child(progress()).mount().unwrap();
    let root = mount.tree().root();
    let original = mount.tree().get(root).unwrap().children[0];
    let inserted = mount.insert_child(root, None, progress()).unwrap();

    {
        let tree = mount.tree();
        let expected = tree.presentation::<AccessSemantics>(original).unwrap();
        assert_eq!(
            tree.presentation::<AccessSemantics>(inserted),
            Some(expected)
        );
        assert!(!expected.focusable);
        assert!(expected.actions.is_empty());
    }
    let original = mount.root().children().item(0).unwrap();
    let inserted = mount.root().children().item(1).unwrap();
    for (name, value) in [
        ("role", "progressbar"),
        ("aria-label", "Export"),
        ("aria-valuemin", "0"),
        ("aria-valuemax", "100"),
        ("aria-valuenow", "12"),
        ("aria-valuetext", "12%"),
    ] {
        assert_eq!(
            inserted.get_attribute(name).as_deref(),
            Some(value),
            "{name}"
        );
    }
    assert!(!inserted.has_attribute("tabindex"));
    let style = |bar: &Element, slot, property| {
        bar.query_selector(slot)
            .unwrap()
            .unwrap()
            .unchecked_ref::<HtmlElement>()
            .style()
            .get_property_value(property)
            .unwrap()
    };
    for (slot, property) in [
        ("[data-slot=progress-label]", "line-height"),
        (
            "[data-slot=progress-indicator]",
            "border-start-start-radius",
        ),
    ] {
        let expected = style(&original, slot, property);
        assert!(!expected.is_empty());
        assert_eq!(style(&inserted, slot, property), expected);
    }

    let timed = progress().value_after(Duration::from_millis(20), 30.);
    assert!(matches!(
        mount.insert_child(root, None, timed),
        Err(DomUpdateError::UnsupportedInsertion)
    ));
    assert_eq!(mount.root().children().length(), 2);
    host.remove();
}

#[wasm_bindgen_test]
async fn timed_update_expires_only_the_owned_range_value() {
    let host = document().create_element("div").unwrap();
    host.set_id("app");
    document().body().unwrap().append_child(&host).unwrap();
    let mount = Mikui::new()
        .unwrap()
        .child(
            Progress::new("Export")
                .value(12.)
                .show_value(true)
                .value_after(Duration::from_millis(20), None),
        )
        .mount()
        .unwrap();
    let bar = mount
        .root()
        .query_selector("[role=progressbar]")
        .unwrap()
        .unwrap();
    assert_eq!(bar.get_attribute("aria-valuenow").as_deref(), Some("12"));
    bar.set_attribute("data-host", "keep").unwrap();
    JsFuture::from(js_sys::Promise::new(&mut |resolve, _| {
        web_sys::window()
            .unwrap()
            .set_timeout_with_callback_and_timeout_and_arguments_0(&resolve, 70)
            .unwrap();
    }))
    .await
    .unwrap();
    assert!(!bar.has_attribute("aria-valuenow"));
    assert_eq!(bar.get_attribute("data-host").as_deref(), Some("keep"));
    assert_eq!(
        bar.get_attribute("aria-valuetext").as_deref(),
        Some("In progress")
    );
    assert_eq!(
        bar.query_selector("[data-slot=progress-value]")
            .unwrap()
            .unwrap()
            .text_content()
            .as_deref(),
        Some("In progress")
    );
    host.remove();
}
