//! What the stylesheet's hand rules keep over the measured Button rules.
#![cfg(target_arch = "wasm32")]

use mikui_core::components::{Button, Kbd, Mikui};
use mikui_runtime::ButtonSize;
use mikui_web::render::{render_tree, WebRendererRegistry};
use mikui_web::utils::document;
use mikui_web::DEFAULT_COMPONENT_CSS;
use std::{cell::RefCell, rc::Rc};
use wasm_bindgen_test::*;
use web_sys::{wasm_bindgen, wasm_bindgen::JsCast, Element, HtmlElement};

wasm_bindgen_test_configure!(run_in_browser);

/// An application's utilities, both outside any layer and in Tailwind's.
const APP: &str = ":root { --muted: rgb(1, 2, 3); --ring: rgb(4, 5, 6) }
    .w-40 { width: 160px } .rounded-none { border-radius: 0 }
    @layer utilities { .bg-app { background-color: rgb(7, 8, 9) } .opacity-20 { opacity: .2 } }";
const STILL: &str = "* { transition: none !important }";

struct Page(Element, Element);

impl Page {
    fn new(html: &str, extra: &str) -> Self {
        let body = document().body().unwrap();
        let style = document().create_element("style").unwrap();
        style.set_text_content(Some(&format!("{DEFAULT_COMPONENT_CSS}{APP}{extra}")));
        body.append_child(&style).unwrap();
        let root = document().create_element("div").unwrap();
        root.set_attribute("data-mikui-root", "").unwrap();
        root.set_inner_html(html);
        body.append_child(&root).unwrap();
        Self(root, style)
    }

    fn get(&self, selector: &str) -> Element {
        self.0.query_selector(selector).unwrap().unwrap()
    }

    fn css(&self, selector: &str, property: &str) -> String {
        css(&self.get(selector), property)
    }

    fn focus(&self, selector: &str) {
        self.get(selector)
            .unchecked_into::<HtmlElement>()
            .focus()
            .unwrap();
    }
}

impl Drop for Page {
    fn drop(&mut self) {
        self.0.remove();
        self.1.remove();
    }
}

fn css(element: &Element, property: &str) -> String {
    web_sys::window()
        .unwrap()
        .get_computed_style(element)
        .unwrap()
        .unwrap()
        .get_property_value(property)
        .unwrap()
}

const CORNERS: [&str; 4] = [
    "border-top-left-radius",
    "border-top-right-radius",
    "border-bottom-right-radius",
    "border-bottom-left-radius",
];

fn button(id: &str, size: &str, rest: &str) -> String {
    format!("<button id={id} class='btn btn-outline' data-size={size} {rest}>Go</button>")
}

#[wasm_bindgen_test]
fn hand_rules_and_application_classes_win_over_the_measured_ones() {
    let page = Page::new(
        &format!(
            "{}{}{}{}<button id=avatar class='btn btn-ghost' data-size=icon-xs
                style='--mikui-button-avatar-size:40px'><span data-slot=avatar></span></button>
             <button id=app class='btn btn-outline w-40 rounded-none bg-app opacity-20'
                data-size=default>Go</button>
             <button id=ends class='btn btn-outline' data-size=default><svg data-icon=inline-start></svg>Go<svg
                data-icon=inline-end></svg></button>
             <button id=hint class='btn btn-outline' data-size=default>Go<span data-button-end>Ctrl K</span></button>
             <a id=off class='btn btn-outline' data-size=default aria-disabled=true>Go</a>",
            button("plain", "default", ""),
            button("round", "default", "data-rounded=true"),
            button("ring", "default", "data-focus-border=ring"),
            button("dis", "default", "disabled"),
        ),
        STILL,
    );
    // A dialog stands outside the tree's root.
    let outside = Page::new(&button("panel", "default", ""), STILL);
    outside.0.remove_attribute("data-mikui-root").unwrap();
    outside.0.set_class_name("mikui-dialog");
    assert_eq!(
        outside.css("#panel", "height"),
        page.css("#plain", "height")
    );
    drop(outside);
    assert_eq!(page.css("#round", "border-top-left-radius"), "9999px");
    page.focus("#ring");
    assert_eq!(page.css("#ring", "border-top-color"), "rgb(4, 5, 6)");
    assert_eq!(page.css("#plain", "cursor"), "default");
    assert_eq!(page.css("#dis", "pointer-events"), "auto");
    assert_eq!(page.css("#dis", "opacity"), "0.5");
    assert_eq!(page.css("#off", "opacity"), "0.5");
    assert_eq!(page.css("#off", "pointer-events"), "auto");
    assert_eq!(page.css("#off", "cursor"), "default");
    assert_eq!(page.css("#avatar", "min-width"), "40px");
    assert_eq!(page.css("#avatar", "min-height"), "40px");
    assert_eq!(page.css("#app", "width"), "160px");
    assert_eq!(page.css("#app", "border-top-left-radius"), "0px");
    assert_eq!(page.css("#app", "background-color"), "rgb(7, 8, 9)");
    assert_eq!(page.css("#app", "opacity"), "0.2");
    for dir in ["ltr", "rtl"] {
        page.0.set_attribute("dir", dir).unwrap();
        assert_eq!(page.css("#ends", "padding-left"), "8px", "{dir}");
        assert_eq!(page.css("#ends", "padding-right"), "8px", "{dir}");
    }
    assert_ne!(page.css("#hint > span", "width"), "16px");
    assert_eq!(page.css("#hint > span", "pointer-events"), "none");
}

#[wasm_bindgen_test]
fn a_button_group_keeps_its_joined_edges() {
    let input = "<input class=text-field>";
    let menu = format!(
        "<div data-slot=dropdown>{}</div>",
        button("menu", "default", "data-slot=dropdown-trigger")
    );
    let member = format!(
        "<div data-group-member>{}</div>",
        button("member", "default", "")
    );
    let last = button("last", "sm", "");
    let page = Page::new(
        &format!(
            "<div data-slot=button-group data-orientation=horizontal>{}{input}{menu}{member}{last}</div>",
            button("first", "xs", "")
        ),
        STILL,
    );
    let group = page.get("[data-slot=button-group]");
    for (orientation, before, after, width) in [
        ("horizontal", [0, 3], [1, 2], "border-left-width"),
        ("vertical", [0, 1], [2, 3], "border-top-width"),
    ] {
        group
            .set_attribute("data-orientation", orientation)
            .unwrap();
        for item in ["#first", "input", "#menu", "#member", "#last"] {
            for corner in before {
                let value = page.css(item, CORNERS[corner]);
                assert_eq!(
                    value == "0px",
                    item != "#first",
                    "{orientation} {item} {corner}"
                );
            }
            for corner in after {
                let value = page.css(item, CORNERS[corner]);
                assert_eq!(
                    value == "0px",
                    item != "#last",
                    "{orientation} {item} {corner}"
                );
            }
            let edge = page.css(item, width);
            assert_eq!(edge == "0px", item != "#first", "{orientation} {item}");
        }
    }
}

#[wasm_bindgen_test]
fn component_rules_win_on_their_buttons() {
    let page = Page::new(
        "<div class=input-group><div><button id=group class='btn btn-ghost' data-size=xs>Go</button></div></div>
         <div class=command-panel style='width:300px'><button id=option
            class='btn btn-ghost command-option command-item-highlighted' data-size=default>Go</button></div>
         <ol data-slot=breadcrumb-list><li data-slot=breadcrumb-item><a id=crumb href='#x'
            class='btn btn-link' data-size=default>Go</a></li></ol>
         <div data-equal-children><button id=equal class='btn btn-outline' data-size=default>Go</button></div>
         <div data-slot=field data-orientation=responsive style='width:300px'><button id=narrow
            class='btn btn-outline' data-size=default>Go</button></div>
         <span id=start style='display:flex;justify-content:flex-start'></span>",
        STILL,
    );
    for (property, value) in [
        ("height", "24px"),
        ("justify-content", "center"),
        ("border-top-left-radius", "5px"),
        ("padding-left", "8px"),
    ] {
        assert_eq!(page.css("#group", property), value, "{property}");
    }
    for (property, value) in [
        ("width", "300px"),
        ("font-weight", "400"),
        ("border-top-left-radius", "4px"),
        ("background-color", "rgb(1, 2, 3)"),
    ] {
        assert_eq!(page.css("#option", property), value, "{property}");
    }
    assert_eq!(
        page.css("#option", "justify-content"),
        page.css("#start", "justify-content")
    );
    assert_eq!(page.css("#equal", "min-width"), "0px");
    assert_eq!(page.css("#narrow", "width"), "300px");
    page.focus("#crumb");
    assert_eq!(page.css("#crumb", "outline-style"), "auto");
    assert_eq!(page.css("#crumb", "box-shadow"), "none");
}

#[wasm_bindgen_test]
fn a_measured_button_transitions_unless_motion_is_reduced() {
    let page = Page::new(&button("plain", "default", ""), "");
    let root = document().document_element().unwrap();
    assert_eq!(page.css("#plain", "transition-property"), "all");
    assert_eq!(page.css("#plain", "transition-duration"), "0.15s");
    root.set_attribute("data-mikui-reduced-motion", "").unwrap();
    assert_eq!(page.css("#plain", "transition-property"), "none");
    root.remove_attribute("data-mikui-reduced-motion").unwrap();
}

#[wasm_bindgen_test]
fn an_input_group_button_does_not_transition_under_reduced_motion() {
    let page = Page::new(
        "<div class=input-group><div><button id=group class='btn btn-ghost' data-size=xs>Go</button></div></div>",
        "",
    );
    let root = document().document_element().unwrap();
    root.set_attribute("data-mikui-reduced-motion", "").unwrap();
    assert_eq!(page.css("#group", "transition-property"), "none");
    root.remove_attribute("data-mikui-reduced-motion").unwrap();
}

#[wasm_bindgen_test]
fn an_application_width_wins_over_a_button_with_a_shortcut() {
    let style = document().create_element("style").unwrap();
    style.set_text_content(Some(&format!("{DEFAULT_COMPONENT_CSS}{APP}")));
    let body = document().body().unwrap();
    body.append_child(&style).unwrap();
    let button = Button::new("Go")
        .size(ButtonSize::Sm)
        .class("w-40")
        .shortcut(Kbd::new("K"));
    let (tree, _) = Mikui::new().child(button).into_parts();
    let owner = Rc::new(RefCell::new(tree));
    let registry = WebRendererRegistry::with_defaults();
    let wrapper = render_tree(&owner.borrow(), &document(), &registry, "", &owner).unwrap();
    body.append_child(&wrapper).unwrap();
    let button = wrapper.query_selector("button").unwrap().unwrap();
    assert!(button
        .query_selector("[data-button-end]")
        .unwrap()
        .is_some());
    assert_eq!(css(&button, "width"), "160px");
    wrapper.remove();
    style.remove();
}

#[wasm_bindgen_test]
fn only_an_inline_button_carries_its_values() {
    let sizes = [ButtonSize::Inline, ButtonSize::Sm, ButtonSize::Icon];
    let (tree, _) = sizes
        .into_iter()
        .fold(Mikui::new(), |ui, size| {
            ui.child(Button::new("Go").size(size))
        })
        .into_parts();
    let owner = Rc::new(RefCell::new(tree));
    let registry = WebRendererRegistry::with_defaults();
    let wrapper = render_tree(&owner.borrow(), &document(), &registry, "", &owner).unwrap();
    let buttons = wrapper.query_selector_all("button").unwrap();
    for (index, size) in sizes.into_iter().enumerate() {
        let button: Element = buttons.item(index as u32).unwrap().unchecked_into();
        let written = button.get_attribute("style").unwrap_or_default();
        assert_eq!(
            written.contains("--button-"),
            size == ButtonSize::Inline,
            "{written}"
        );
    }
}

#[wasm_bindgen_test]
fn a_hovered_link_is_underlined_over_its_size() {
    // A test cannot hover: the rules are read under an attribute instead.
    let hovering = DEFAULT_COMPONENT_CSS.replace(":hover", "[data-test-hover]");
    let style = document().create_element("style").unwrap();
    style.set_text_content(Some(&format!("{hovering}{STILL}")));
    let root = document().create_element("div").unwrap();
    root.set_attribute("data-mikui-root", "").unwrap();
    root.set_inner_html("<a href='#x' class='btn btn-link' data-size=sm data-test-hover>Go</a>");
    let body = document().body().unwrap();
    body.append_child(&style).unwrap();
    body.append_child(&root).unwrap();
    let link = root.first_element_child().unwrap();
    assert_eq!(css(&link, "text-decoration-line"), "underline");
    style.remove();
    root.remove();
}

#[wasm_bindgen_test]
fn a_disabled_link_blocks_what_is_under_it() {
    const BOX: &str = "style='position:absolute;left:0;top:0;width:100px;height:40px'";
    let page = Page::new(
        &format!(
            "<div style='position:fixed;left:0;top:0;z-index:2147483647'>\
             <button {BOX}>Under</button>\
             <a id=off class='btn btn-outline' data-size=default aria-disabled=true {BOX}>Go</a></div>"
        ),
        STILL,
    );
    let hit = document().element_from_point(10.0, 10.0).unwrap();
    assert_eq!(hit.id(), "off");
    drop(page);
}

#[wasm_bindgen_test]
fn no_rule_for_hover_or_press_applies_to_a_disabled_link() {
    // A test cannot hover or press: each selector is tried with the state on and
    // off, and applies through it when only the first matches.
    let through_state = js_sys::Function::new_with_args(
        "sheet, link",
        "const walk = (rules, parent) => [...rules].flatMap(rule => {
             // A nested rule says its parent with `&`, or means a descendant of it.
             const own = rule.selectorText;
             const full = !own || !parent ? own : own.includes('&')
                 ? own.replaceAll('&', `:is(${parent})`) : `:is(${parent}) ${own}`;
             return [...(full && !full.includes('::') ? [full] : []),
                 ...walk(rule.cssRules ?? [], full ?? parent)];
         });
         const set = (selector, state) => selector.replace(/:(hover|active)(?![\\w-])/g, state);
         return walk(sheet.sheet.cssRules, null).filter(selector =>
             link.matches(set(selector, ':defined')) && !link.matches(set(selector, ':not(:defined)'))).length;",
    );
    let page = Page::new("<a class=btn data-size=default href='#x'>Go</a>", "");
    let link = page.get("a");
    let count = || {
        through_state
            .call2(&wasm_bindgen::JsValue::NULL, &page.1, &link)
            .unwrap()
            .as_f64()
            .unwrap()
    };
    for theme in ["", "dark"] {
        page.0.set_class_name(theme);
        for variant in [
            "primary",
            "outline",
            "secondary",
            "ghost",
            "destructive",
            "link",
        ] {
            link.set_class_name(&format!("btn btn-{variant}"));
            for (popup, expanded) in [(false, false), (false, true), (true, false), (true, true)] {
                for (name, on) in [("aria-haspopup", popup), ("aria-expanded", expanded)] {
                    if on {
                        link.set_attribute(name, "true").unwrap();
                    } else {
                        link.remove_attribute(name).unwrap();
                    }
                }
                let at = format!("{theme} {variant} popup={popup} expanded={expanded}");
                link.remove_attribute("aria-disabled").unwrap();
                assert!(count() > 0.0, "no rule for an enabled link: {at}");
                link.set_attribute("aria-disabled", "true").unwrap();
                assert_eq!(count(), 0.0, "{at}");
            }
        }
    }
}
