#![cfg(target_arch = "wasm32")]
//! A container's size class reaches its texts in the DOM, on a 16px page.
//!
//! `wasm-pack test --headless --chrome crates/web`.

use mikui_web::prelude::*;
use wasm_bindgen_test::*;
use web_sys::Element;

wasm_bindgen_test_configure!(run_in_browser);

/// The computed font size and line height.
fn typed(element: &Element) -> [String; 2] {
    let style = web_sys::window()
        .unwrap()
        .get_computed_style(element)
        .unwrap()
        .unwrap();
    ["font-size", "line-height"].map(|name| style.get_property_value(name).unwrap())
}

fn assert_typed(root: &Element, selector: &str, size: &str, line: &str) {
    let found = root.query_selector(selector).unwrap().expect(selector);
    assert_eq!(typed(&found), [size, line], "{selector}");
}

fn view(class: &str, content: &str) -> View {
    View::new()
        .class(class)
        .child(Text::new(content).class(content))
}

#[wasm_bindgen_test]
fn plain_text_takes_the_size_of_the_containers_around_it() {
    let document = document();
    let body = document.body().unwrap();
    body.set_attribute("style", "font-size: 16px").unwrap();
    let style = document.create_element("style").unwrap();
    style.set_text_content(Some(include_str!("../styles.css")));
    body.append_child(&style).unwrap();
    let host = document.create_element("div").unwrap();
    host.set_id("app");
    body.append_child(&host).unwrap();
    let heading = || Text::new("title").variant(TextVariant::Heading1);
    let mount = Mikui::new()
        .unwrap()
        .child(view("text-xs", "a"))
        .child(view("text-sm", "b"))
        .child(view("text-lg", "c"))
        .child(View::new().class("text-lg").child(view("text-xs", "d")))
        .child(
            View::new()
                .class("text-sm")
                .child(Text::new("own").class("text-xl"))
                .child(heading())
                .child(TextField::new("field")),
        )
        .child(View::new().class("text-lg").child(TextField::new("large")))
        .child(
            Table::new().row(
                TableRow::new().cell(
                    TableCell::new().child(
                        view("text-lg", "e")
                            .child(heading())
                            .child(TextField::new("in a cell")),
                    ),
                ),
            ),
        )
        .child(Table::new().class("text-xs").row(
            TableRow::new().cell(TableCell::new().child(view("text-lg", "f").child(heading()))),
        ))
        .mount()
        .unwrap();
    let root = mount.root();
    // Plain texts carry their content as their class, to be found by it.
    assert_typed(root, "p.a", "12px", "16px");
    assert_typed(root, "p.b", "14px", "20px");
    assert_typed(root, "p.c", "18px", "28px");
    assert_typed(root, "p.d", "12px", "16px");
    assert_typed(root, "p.text-xl", "20px", "28px");
    // Its size stays; its line is the container's ratio, as before.
    assert_typed(root, "div.text-sm > h1", "32px", "45.7143px");
    // A field has a size of its own, which only the window's width changes.
    let wide = web_sys::window()
        .unwrap()
        .match_media("(min-width: 768px)")
        .unwrap()
        .unwrap()
        .matches();
    let (size, line) = if wide {
        ("14px", "20px")
    } else {
        ("16px", "24px")
    };
    assert_typed(root, "div.text-sm > input", size, line);
    assert_typed(root, "div.text-lg > input", size, line);
    assert_typed(root, "td p.e", "18px", "28px");
    assert_typed(root, "td h1", "28px", "43.5556px");
    assert_typed(root, "td input", size, line);
    assert_typed(root, "table.text-xs h1", "24px", "37.3333px");

    // A list is a container too.
    let list = document.create_element("ol").unwrap();
    list.set_class_name("text-lg");
    list.set_inner_html(
        "<li><h1></h1><input class=\"text-field\"><select class=\"select\"></select></li>",
    );
    root.append_child(&list).unwrap();
    assert_typed(root, "ol h1", "32px", "49.7778px");
    assert_typed(root, "ol input", size, line);
    assert_typed(root, "ol select", "16px", "normal");
    list.remove();

    // Also on a page with another size.
    body.set_attribute("style", "font-size: 14px").unwrap();
    assert_typed(root, "div.text-sm > h1", "28px", "40px");
    assert_typed(root, "div.text-sm > input", size, line);
    body.set_attribute("style", "font-size: 16px").unwrap();

    // Inside a component with a text size of its own, that one counts.
    let item = document.create_element("div").unwrap();
    item.set_class_name("text-lg");
    for inner in [
        r#"class="mikui-item""#,
        r#"data-slot="accordion-content" style="--accordion-font: 14px""#,
    ] {
        item.set_inner_html(&format!(
            r#"<div {inner}><h4>a</h4><input class="text-field"><select class="select"></select></div>"#
        ));
        root.append_child(&item).unwrap();
        for (part, size) in [("h4", "14px"), ("input", size), ("select", "14px")] {
            let found = item.query_selector(part).unwrap().unwrap();
            assert_eq!(typed(&found)[0], size, "{part} in {inner}");
        }
    }
    item.remove();

    // What any patch of a container's class does: CSS alone carries it down.
    let text = root.query_selector("p.a").unwrap().unwrap();
    let container = text.parent_element().unwrap();
    container.set_attribute("class", "text-2xl").unwrap();
    assert_typed(root, "p.a", "24px", "32px");
    container.remove_attribute("class").unwrap();
    assert_typed(root, "p.a", "16px", "24px");

    drop(mount);
    host.remove();
    style.remove();
    body.remove_attribute("style").unwrap();
}
