#![cfg(target_arch = "wasm32")]
//! The text of the text entries in the DOM: size, line, weight and placeholder.
//! An iframe gives a window width below and above the 768px breakpoint.
//!
//! `wasm-pack test --headless --chrome crates/web`.

use std::{cell::RefCell, rc::Rc};

use mikui_core::components::{
    combobox::ComboboxAppearance, Combobox, InputOtp, Mikui, TextField, Textarea, View,
};
use mikui_web::render::{render_tree, WebRendererRegistry};
use mikui_web::utils::document;
use wasm_bindgen::JsCast;
use wasm_bindgen_test::*;
use web_sys::{CssStyleDeclaration, Document, Element, HtmlIFrameElement};

wasm_bindgen_test_configure!(run_in_browser);

const SIZES: [&str; 3] = ["text-xs", "text-sm", "text-xl"];

fn combobox(multiple: bool) -> Combobox {
    Combobox::new(if multiple { "chips" } else { "single" })
        .appearance(ComboboxAppearance {
            nova: true,
            multiple,
            ..Default::default()
        })
        .item("Item")
}

fn app() -> Mikui {
    let field = |class: &str| TextField::new("").placeholder("p").class(class);
    let area = |class: &str| Textarea::new("").placeholder("p").class(class);
    let mut app = Mikui::new()
        .child(View::new().class("plain").child(field("")).child(area("")))
        .child(
            View::new()
                .class("text-sm sized")
                .child(field(""))
                .child(area("")),
        )
        .child(combobox(false))
        .child(combobox(true))
        .child(
            View::new()
                .class("code")
                .child(InputOtp::new(4).display_slots()),
        )
        .child(
            View::new()
                .class("large")
                .child(InputOtp::new(4).display_slots().large(true)),
        );
    for size in SIZES {
        let class = format!("own-{size}");
        app = app.child(
            View::new()
                .class(class)
                .child(field(size))
                .child(area(size)),
        );
    }
    app
}

/// The app in a window of `width` pixels.
fn mount(width: u32) -> (HtmlIFrameElement, Document, Element) {
    let frame: HtmlIFrameElement = document()
        .create_element("iframe")
        .unwrap()
        .dyn_into()
        .unwrap();
    frame.set_width(&width.to_string());
    document().body().unwrap().append_child(&frame).unwrap();
    let inner = frame.content_document().unwrap();
    let body = inner.body().unwrap();
    let style = inner.create_element("style").unwrap();
    style.set_text_content(Some(&format!(
        "{}\n:root {{ --foreground: rgb(100, 0, 0); --muted-foreground: rgb(10, 20, 30); }}",
        include_str!("../styles.css")
    )));
    body.append_child(&style).unwrap();
    let (tree, _) = app().into_parts();
    let owner = Rc::new(RefCell::new(tree));
    let root = render_tree(
        &owner.borrow(),
        &document(),
        &WebRendererRegistry::with_defaults(),
        "",
        &owner,
    )
    .unwrap();
    // The renderer casts to this window's types: copy the result over.
    let root: Element = inner
        .import_node_with_deep(&root, true)
        .unwrap()
        .unchecked_into();
    body.append_child(&root).unwrap();
    (frame, inner, root)
}

fn style(inner: &Document, element: &Element, pseudo: &str) -> CssStyleDeclaration {
    inner
        .default_view()
        .unwrap()
        .get_computed_style_with_pseudo_elt(element, pseudo)
        .unwrap()
        .unwrap()
}

fn read<const N: usize>(style: &CssStyleDeclaration, names: [&str; N]) -> [String; N] {
    names.map(|name| style.get_property_value(name).unwrap())
}

/// Every element of `selector` has this size and line, at weight 400.
fn assert_text(inner: &Document, root: &Element, selector: &str, size: &str, line: &str) {
    let found = root.query_selector_all(selector).unwrap();
    assert!(found.length() > 0, "{selector}");
    for at in 0..found.length() {
        let element: Element = found.get(at).unwrap().unchecked_into();
        assert_eq!(
            read(
                &style(inner, &element, ""),
                ["font-size", "line-height", "font-weight"]
            ),
            [size, line, "400"],
            "{selector} #{at}"
        );
    }
}

fn placeholder(inner: &Document, root: &Element, selector: &str) -> [String; 2] {
    let element = root.query_selector(selector).unwrap().expect(selector);
    read(
        &style(inner, &element, "::placeholder"),
        ["color", "opacity"],
    )
}

const FIELDS: [&str; 5] = [
    ".plain input",
    ".plain textarea",
    ".sized input",
    ".sized textarea",
    ".combobox:not([data-combobox-multiple]) .combobox-input",
];

#[wasm_bindgen_test]
fn fields_have_the_references_text_on_both_sides_of_the_breakpoint() {
    for (width, size, line) in [(600, "16px", "24px"), (900, "14px", "20px")] {
        let (frame, inner, root) = mount(width);
        let body = inner.body().unwrap();
        for page in ["14px", "20px"] {
            body.set_attribute("style", &format!("font-size: {page}"))
                .unwrap();
            for selector in FIELDS {
                assert_text(&inner, &root, selector, size, line);
                assert_eq!(
                    placeholder(&inner, &root, selector),
                    ["rgb(10, 20, 30)", "1"],
                    "{selector} at {width}"
                );
            }
            for (class, own, own_line) in [
                ("text-xs", "12px", "16px"),
                ("text-sm", "14px", "20px"),
                ("text-xl", "20px", "28px"),
            ] {
                for part in ["input", "textarea"] {
                    let selector = format!(".own-{class} {part}");
                    assert_text(&inner, &root, &selector, own, own_line);
                }
            }
            let chips = "[data-combobox-multiple] .combobox-input";
            assert_text(&inner, &root, chips, "14px", "20px");
            assert_text(
                &inner,
                &root,
                ".code [data-slot=input-otp-slot]",
                "14px",
                "20px",
            );
            assert_text(
                &inner,
                &root,
                ".large [data-slot=input-otp-slot]",
                "20px",
                "28px",
            );
            let half = inner.create_element("div").unwrap();
            half.set_attribute(
                "style",
                "color: color-mix(in oklab, rgb(100, 0, 0) 50%, transparent)",
            )
            .unwrap();
            body.append_child(&half).unwrap();
            assert_eq!(
                placeholder(&inner, &root, chips),
                [
                    read(&style(&inner, &half, ""), ["color"])[0].clone(),
                    "1".into()
                ],
                "chips at {width}"
            );
            half.remove();
        }
        frame.remove();
    }
}

/// Below the breakpoint the line is taller, the Input is not; one that has a
/// size class is as high as its own line.
#[wasm_bindgen_test]
fn a_narrow_input_keeps_its_height_and_padding() {
    let (frame, inner, root) = mount(600);
    for (selector, height) in [
        (".plain input", "32px"),
        (".own-text-xs input", "26px"),
        (".own-text-xl input", "38px"),
    ] {
        let input = root.query_selector(selector).unwrap().expect(selector);
        assert_eq!(
            read(
                &style(&inner, &input, ""),
                ["padding-top", "padding-bottom"]
            ),
            ["4px", "4px"],
            "{selector}"
        );
        let box_height = input.get_bounding_client_rect().height();
        assert_eq!(format!("{box_height}px"), height, "{selector}");
    }
    frame.remove();
}
