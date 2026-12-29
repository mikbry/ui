#![cfg(target_arch = "wasm32")]

use std::{cell::RefCell, rc::Rc};

use mikui_core::components::{
    Button, ButtonSize, InputGroup, InputGroupAlign, Mikui, Text, TextField,
};
use mikui_runtime::TextVariant;
use mikui_web::{
    render::{render_tree, WebRendererRegistry},
    utils::{document, window},
};
use wasm_bindgen::JsCast;
use wasm_bindgen_test::*;

wasm_bindgen_test_configure!(run_in_browser);

#[wasm_bindgen_test]
fn host_markup_renders_inline_through_the_default_dom_renderer() {
    let markup = concat!(
        "<p><em>one</em> <i>two</i> <strong>three</strong> <b>four</b> ",
        "<small><strong><em>five</em></strong></small><br>six</p>",
        "<p><span style='display:none'>seven</span> ",
        "<img src='ignored' /> <a href='ignored'>eight</a> ",
        "&lt;img&gt;</p>"
    );
    let (tree, _) = Mikui::new()
        .child(Text::from_markup(markup).class("text-foreground"))
        .child(Text::new("<em>literal</em>"))
        .into_parts();
    let owner = Rc::new(RefCell::new(tree));
    let document = document();
    let wrapper = render_tree(
        &owner.borrow(),
        &document,
        &WebRendererRegistry::with_defaults(),
        "",
        &owner,
    )
    .unwrap();
    document.body().unwrap().append_child(&wrapper).unwrap();
    let rich = wrapper.children().item(0).unwrap();
    let plain = wrapper.children().item(1).unwrap();
    let style = |selector: &str, property: &str| {
        let element = rich.query_selector(selector).unwrap().unwrap();
        window()
            .get_computed_style(&element)
            .unwrap()
            .unwrap()
            .get_property_value(property)
            .unwrap()
    };

    assert_eq!(rich.class_name(), "text-foreground");
    assert_eq!(style("em", "font-style"), "italic");
    assert_eq!(style("strong", "font-weight"), "700");
    assert_eq!(style("strong em small", "font-style"), "italic");
    assert_eq!(style("strong em small", "font-weight"), "700");
    let small: f32 = style("small", "font-size")
        .trim_end_matches("px")
        .parse()
        .unwrap();
    let normal: f32 = style("span", "font-size")
        .trim_end_matches("px")
        .parse()
        .unwrap();
    assert!(small < normal);
    assert_eq!(rich.get_elements_by_tag_name("em").length(), 3);
    assert_eq!(rich.get_elements_by_tag_name("strong").length(), 3);
    assert_eq!(rich.get_elements_by_tag_name("br").length(), 3);
    assert!(rich
        .query_selector("a,img,[href],[src],[style]")
        .unwrap()
        .is_none());
    assert_eq!(
        rich.text_content().unwrap(),
        "one two three four fivesixseven  eight <img>"
    );
    assert_eq!(plain.text_content().unwrap(), "<em>literal</em>");
    assert_eq!(plain.children().length(), 0);
    wrapper.remove();
}

#[wasm_bindgen_test]
fn rich_labels_keep_leading_nonbreaking_spaces_after_paragraph_breaks() {
    let document = document();
    for (space, entity) in [
        ('\u{00a0}', "&nbsp;"),
        ('\u{202f}', "&#x202f;"),
        ('\u{2007}', "&#8199;"),
    ] {
        let literal = space.to_string();
        for source in [literal.as_str(), entity] {
            let label = Text::from_markup(&format!("<p>A</p><p>{source}<strong>B</strong></p>"))
                .variant(TextVariant::Label);
            assert_eq!(label.content(), format!("A\n\n{space}B"));
            let (tree, _) = Mikui::new().child(label).into_parts();
            let owner = Rc::new(RefCell::new(tree));
            let wrapper = render_tree(
                &owner.borrow(),
                &document,
                &WebRendererRegistry::with_defaults(),
                "",
                &owner,
            )
            .unwrap();
            let label = wrapper.children().item(0).unwrap();
            assert_eq!(label.tag_name(), "LABEL");
            label
                .set_attribute("style", "display:block;width:8px;font:16px monospace")
                .unwrap();
            document.body().unwrap().append_child(&wrapper).unwrap();

            assert_eq!(label.text_content().unwrap(), format!("A{space}B"));
            assert_eq!(label.get_elements_by_tag_name("br").length(), 2);
            let gap = label.children().item(3).unwrap().get_bounding_client_rect();
            let bold = label
                .query_selector("strong")
                .unwrap()
                .unwrap()
                .get_bounding_client_rect();
            assert!(gap.width() > 0.0, "{space:?}");
            assert!((bold.left() - gap.right()).abs() < 0.1, "{space:?}");
            assert!((bold.top() - gap.top()).abs() < 0.1, "{space:?}");
            wrapper.remove();
        }
    }
}

/// A caller's justification places a Button's content, in a right-to-left
/// scope and in an Input Group too. The page's utility rule is injected here.
#[wasm_bindgen_test]
fn a_callers_justify_start_places_the_content_of_a_button() {
    let document = document();
    let style = document.create_element("style").unwrap();
    style.set_text_content(Some(&format!(
        "{}\n.justify-start {{ justify-content: flex-start; }} .wide {{ width: 200px; }}",
        mikui_web::DEFAULT_COMPONENT_CSS
    )));
    document.body().unwrap().append_child(&style).unwrap();
    let button = || {
        Button::new("Go")
            .size(ButtonSize::Default)
            .class("wide justify-start")
    };
    let (tree, _) = Mikui::new()
        .child(button())
        .child(InputGroup::new(TextField::new("")).action(InputGroupAlign::InlineEnd, button()))
        .into_parts();
    let owner = Rc::new(RefCell::new(tree));
    let wrapper = render_tree(
        &owner.borrow(),
        &document,
        &WebRendererRegistry::with_defaults(),
        "",
        &owner,
    )
    .unwrap();
    wrapper.set_attribute("dir", "rtl").unwrap();
    document.body().unwrap().append_child(&wrapper).unwrap();
    let buttons = wrapper.query_selector_all("button").unwrap();
    assert_eq!(buttons.length(), 2);
    for index in 0..2 {
        let button: web_sys::Element = buttons.item(index).unwrap().dyn_into().unwrap();
        let range = document.create_range().unwrap();
        range.select_node_contents(&button).unwrap();
        let gap =
            button.get_bounding_client_rect().right() - range.get_bounding_client_rect().right();
        // The start is at the right: the padding and the border, not half the
        // button.
        assert!(gap < 20.0, "button {index}: {gap}");
    }
    wrapper.remove();
    style.remove();
}
