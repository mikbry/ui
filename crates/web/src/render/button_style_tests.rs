use super::*;
use wasm_bindgen_test::wasm_bindgen_test;

#[wasm_bindgen_test]
fn a_change_of_size_or_variant_leaves_no_stale_value() {
    if web_sys::window().is_none() {
        return;
    }
    let element = crate::utils::document().create_element("button").unwrap();
    let details = mikui_runtime::ButtonDetails::default();
    let write = |variant, size| {
        let metrics = mikui_style::button::button(size, false);
        apply_inline_button_style(&element, variant, size, metrics, &details).unwrap();
        element.get_attribute("style").unwrap_or_default()
    };
    let link = write(ButtonVariant::Link, "inline");
    assert!(link.contains("--button-hover-decoration: none"), "{link}");
    assert!(!write(ButtonVariant::Link, "sm").contains("--button-"));
    let ghost = write(ButtonVariant::Ghost, "inline");
    let primary = write(ButtonVariant::Primary, "inline");
    let fresh = crate::utils::document().create_element("button").unwrap();
    let metrics = mikui_style::button::button("inline", false);
    apply_inline_button_style(&fresh, ButtonVariant::Primary, "inline", metrics, &details).unwrap();
    assert_ne!(ghost, primary);
    let mut left: Vec<_> = primary.split("; ").collect();
    let written = fresh.get_attribute("style").unwrap();
    let mut right: Vec<_> = written.split("; ").collect();
    left.sort_unstable();
    right.sort_unstable();
    assert_eq!(left, right);
}
