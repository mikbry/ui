#![cfg(target_arch = "wasm32")]

use std::{cell::RefCell, rc::Rc};

use mikui_core::components::{Mikui, Text};
use mikui_runtime::TextVariant;
use mikui_web::{
    render::{render_tree, WebRendererRegistry},
    utils::{document, window},
};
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
