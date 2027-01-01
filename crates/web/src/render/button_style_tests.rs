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

/// A retained element takes the attribute and gives it up again.
#[wasm_bindgen_test]
fn a_retained_button_turns_invalid_and_back() {
    use mikui_core::components::{Button, Mikui};
    use mikui_runtime::view_geometry::ElementAttributes;

    if web_sys::window().is_none() {
        return;
    }
    let document = crate::utils::document();
    let (tree, _) = Mikui::new()
        .child(Button::new("Go").size(mikui_runtime::ButtonSize::Sm))
        .into_parts();
    let node = tree.get(tree.root()).unwrap().children[0];
    let owner = Rc::new(RefCell::new(tree));
    let registry = WebRendererRegistry::with_defaults();
    let wrapper = render_tree(&owner.borrow(), &document, &registry, "", &owner).unwrap();
    let style = document.create_element("style").unwrap();
    style.set_text_content(Some(&format!(
        "{}* {{ transition: none !important }}",
        crate::DEFAULT_COMPONENT_CSS
    )));
    let body = document.body().unwrap();
    body.append_child(&style).unwrap();
    wrapper.set_attribute("data-mikui-root", "").unwrap();
    body.append_child(&wrapper).unwrap();
    let button = wrapper.query_selector("button").unwrap().unwrap();
    let ring = || {
        let computed = web_sys::window().unwrap().get_computed_style(&button);
        let computed = computed.unwrap().unwrap();
        computed.get_property_value("box-shadow").unwrap()
    };
    let output = live_view::Output::mount(&owner.borrow(), &owner, node, &button, node).unwrap();
    assert_eq!(ring(), "none");
    for invalid in [true, false, true] {
        if invalid {
            let says = vec![("aria-invalid", "true".to_owned())];
            owner
                .borrow_mut()
                .set_presentation(node, ElementAttributes(says));
        } else {
            owner
                .borrow_mut()
                .clear_presentation::<ElementAttributes>(node);
        }
        output.sync(&owner.borrow()).unwrap();
        assert_eq!(button.has_attribute("aria-invalid"), invalid);
        assert_eq!(ring() != "none", invalid, "{}", ring());
    }
    wrapper.remove();
    style.remove();
}
