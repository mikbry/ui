//! What the stylesheet's hand rules keep over the measured Button rules.
#![cfg(target_arch = "wasm32")]

use mikui_core::components::{
    Breadcrumb, Button, ButtonGroup, DropdownMenu, Kbd, Mikui, TextField,
};
use mikui_core::components::{Field, Tooltip};
use mikui_runtime::{ButtonSize, ButtonVariant, NodeKind};
use mikui_style::recipe::{Color, Token};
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

const HOST: &str = ".btn { border: 3px solid; border-radius: 20px }
    .btn.btn-outline { border: 3px solid; border-radius: 20px }";

#[wasm_bindgen_test]
fn a_button_group_stays_joined_under_a_host_recipe() {
    // A recipe outside any layer, then one in a layer above ours.
    for host in [HOST.to_string(), format!("@layer components {{ {HOST} }}")] {
        joined_under(&host);
    }
}

fn joined_under(host: &str) {
    let buttons: String = ["first", "middle", "last"]
        .map(|id| button(id, "default", ""))
        .concat();
    let page = Page::new(
        &format!("<div data-slot=button-group>{buttons}</div>"),
        &format!("{STILL}{host}"),
    );
    let group = page.get("[data-slot=button-group]");
    for direction in ["ltr", "rtl"] {
        group.set_attribute("dir", direction).unwrap();
        for orientation in ["horizontal", "vertical"] {
            group
                .set_attribute("data-orientation", orientation)
                .unwrap();
            // The corners and the edge toward the item before, then toward
            // the one after.
            let (before, after, edge) = match (orientation, direction) {
                ("vertical", _) => ([0, 1], [2, 3], "top"),
                (_, "ltr") => ([0, 3], [1, 2], "left"),
                _ => ([1, 2], [0, 3], "right"),
            };
            let edge = format!("border-{edge}-width");
            for (id, first, last) in [
                ("#first", true, false),
                ("#middle", false, false),
                ("#last", false, true),
            ] {
                let at = format!("{direction} {orientation} {id}");
                for (corners, outer) in [(before, first), (after, last)] {
                    for corner in corners {
                        let value = if outer { "20px" } else { "0px" };
                        assert_eq!(page.css(id, CORNERS[corner]), value, "{at} {corner}");
                    }
                }
                let value = if first { "3px" } else { "0px" };
                assert_eq!(page.css(id, &edge), value, "{at}");
            }
        }
    }
}

#[wasm_bindgen_test]
fn a_button_group_raises_the_focused_control_alone() {
    let group = |id: &str| {
        format!(
            "<div data-slot=button-group data-orientation=horizontal>{}{}
             <div data-slot=dropdown>{}</div><div data-group-member>{}</div></div>",
            button(id, "default", ""),
            button(&format!("{id}-invalid"), "default", "aria-invalid=true"),
            button(
                &format!("{id}-menu"),
                "default",
                "data-slot=dropdown-trigger"
            ),
            button(&format!("{id}-member"), "default", ""),
        )
    };
    let page = Page::new(&group("root"), STILL);
    // A panel is drawn outside the root.
    let panel = document().create_element("div").unwrap();
    panel.set_class_name("mikui-dialog");
    panel.set_inner_html(&group("panel"));
    document().body().unwrap().append_child(&panel).unwrap();
    for id in ["root", "panel"] {
        let find = |selector: String| {
            document()
                .query_selector(&selector)
                .unwrap()
                .unwrap()
                .unchecked_into::<HtmlElement>()
        };
        let own = find(format!("#{id}"));
        assert_eq!(
            css(&find(format!("#{id}-invalid")), "border-top-left-radius"),
            "0px"
        );
        own.focus().unwrap();
        let raised = css(&own, "z-index");
        assert_ne!(raised, "auto", "{id}");
        assert_eq!(css(&own, "position"), "relative", "{id}");
        assert_eq!(
            css(&find(format!("#{id}-invalid")), "z-index"),
            "auto",
            "{id}"
        );
        find(format!("#{id}-menu")).focus().unwrap();
        assert_eq!(
            css(&find(format!("#{id}-menu")), "z-index"),
            raised,
            "{id} menu"
        );
        assert_eq!(css(&own, "z-index"), "auto", "{id}");
        find(format!("#{id}-member")).focus().unwrap();
        let member = find(format!("#{id}-member")).parent_element().unwrap();
        assert_eq!(css(&member, "z-index"), raised, "{id} member");
    }
    drop(page);
    panel.remove();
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
    // A test cannot hover, and a headless browser may have no pointer that
    // does: the rules are read under an attribute instead.
    let hovering = DEFAULT_COMPONENT_CSS
        .replace("@media (hover: hover)", "@media all")
        .replace(":hover", "[data-test-hover]");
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
fn a_sized_button_sits_on_the_baseline_and_an_inline_one_in_the_middle() {
    let page = Page::new(
        &format!(
            "{}{}<a id=link class='btn btn-outline' data-size=default>Go</a>",
            button("sized", "default", ""),
            button("inline", "inline", ""),
        ),
        "",
    );
    assert_eq!(page.css("#sized", "vertical-align"), "baseline");
    assert_eq!(page.css("#link", "vertical-align"), "baseline");
    assert_eq!(page.css("#inline", "vertical-align"), "middle");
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

/// A measured colour as the generated rules write it.
fn written(color: Color) -> String {
    match color {
        Color::Token(Token::Destructive) => "var(--destructive)".into(),
        Color::Tint(Token::Destructive, share) => format!(
            "color-mix(in oklab, var(--destructive) {}%, transparent)",
            share * 100.0
        ),
        other => panic!("an invalid Button has no {other:?}"),
    }
}

const RED: &str = ":root { --destructive: rgb(200, 10, 20) }";
const VARIANTS: [(ButtonVariant, &str); 6] = [
    (ButtonVariant::Primary, "primary"),
    (ButtonVariant::Secondary, "secondary"),
    (ButtonVariant::Destructive, "destructive"),
    (ButtonVariant::Outline, "outline"),
    (ButtonVariant::Ghost, "ghost"),
    (ButtonVariant::Link, "link"),
];

/// The Buttons of `ui`, rendered into `page`.
fn render(page: &Page, ui: Mikui) -> Element {
    let (tree, _) = ui.into_parts();
    let owner = Rc::new(RefCell::new(tree));
    let registry = WebRendererRegistry::with_defaults();
    let wrapper = render_tree(&owner.borrow(), &document(), &registry, "", &owner).unwrap();
    page.0.append_child(&wrapper).unwrap();
    wrapper
}

/// The border and shadow the measured rules give an invalid Button here.
fn invalid_look(page: &Page, name: &str, dark: bool, link: bool) -> (String, String) {
    let colors = mikui_style::button::colors(name, dark, false, link);
    let probe = document().create_element("div").unwrap();
    probe
        .set_attribute(
            "style",
            &format!(
                "border: 1px solid {}; box-shadow: 0px 0px 0px {}px {}",
                written(colors.invalid_border),
                mikui_style::button::FOCUS_WIDTH,
                written(colors.invalid_ring)
            ),
        )
        .unwrap();
    page.0.append_child(&probe).unwrap();
    let look = (css(&probe, "border-top-color"), css(&probe, "box-shadow"));
    probe.remove();
    look
}

#[wasm_bindgen_test]
fn an_invalid_button_has_the_measured_border_and_ring() {
    for dark in [false, true] {
        for (variant, name) in VARIANTS {
            for link in [false, true] {
                let page = Page::new("", &format!("{RED}{STILL}"));
                page.0.set_class_name(if dark { "dark" } else { "" });
                let make = |invalid| {
                    let button = Button::new("Go")
                        .variant(variant)
                        .size(ButtonSize::Default)
                        .invalid(invalid);
                    if link {
                        button.link("#x")
                    } else {
                        button
                    }
                };
                let wrapper = render(&page, Mikui::new().child(make(true)).child(make(false)));
                let both = wrapper.query_selector_all(".btn").unwrap();
                let item = |at| both.item(at).unwrap().unchecked_into::<HtmlElement>();
                let (invalid, valid) = (item(0), item(1));
                let at = format!("dark={dark} {name} link={link}");
                assert_eq!(
                    invalid.get_attribute("aria-invalid").as_deref(),
                    Some("true"),
                    "{at}"
                );
                assert!(!valid.has_attribute("aria-invalid"), "{at}");
                let (border, ring) = invalid_look(&page, name, dark, link);
                for focused in [false, true] {
                    if focused {
                        invalid.focus().unwrap();
                        assert!(invalid.matches(":focus-visible").unwrap(), "{at}");
                    }
                    assert_eq!(css(&invalid, "border-top-color"), border, "{at} {focused}");
                    assert_eq!(css(&invalid, "box-shadow"), ring, "{at} {focused}");
                }
                assert_ne!(css(&valid, "box-shadow"), ring, "{at}");
            }
        }
    }
}

#[wasm_bindgen_test]
fn an_owners_attributes_and_its_focus_border_leave_an_invalid_button_invalid() {
    let page = Page::new("", &format!("{RED}{STILL}"));
    let trigger = || {
        Button::new("Go")
            .variant(ButtonVariant::Outline)
            .size(ButtonSize::Default)
            .title("Why")
            .invalid(true)
    };
    let wrapper = render(
        &page,
        Mikui::new()
            .child(DropdownMenu::new(trigger()))
            .child(Tooltip::description(trigger(), "Help")),
    );
    let (border, ring) = invalid_look(&page, "outline", false, false);
    let buttons = wrapper.query_selector_all("button.btn").unwrap();
    assert_eq!(buttons.length(), 2);
    for at in 0..2 {
        let button: HtmlElement = buttons.item(at).unwrap().unchecked_into();
        assert_eq!(
            button.get_attribute("title").as_deref(),
            Some("Why"),
            "{at}"
        );
        assert_eq!(
            button.get_attribute("aria-invalid").as_deref(),
            Some("true"),
            "{at}"
        );
        button.focus().unwrap();
        assert!(button.matches(":focus-visible").unwrap(), "{at}");
        assert_eq!(css(&button, "border-top-color"), border, "{at}");
        assert_eq!(css(&button, "box-shadow"), ring, "{at}");
    }
    let menu: Element = buttons.item(0).unwrap().unchecked_into();
    // The hand rule for a trigger whose focus border is the ring colour.
    menu.set_attribute("data-focus-border", "ring").unwrap();
    menu.unchecked_ref::<HtmlElement>().focus().unwrap();
    assert!(menu.matches(":focus-visible").unwrap());
    assert_eq!(css(&menu, "border-top-color"), border);
}

#[wasm_bindgen_test]
fn an_inline_button_and_one_without_a_size_say_invalid_and_keep_their_look() {
    let page = Page::new("", &format!("{RED}{STILL}"));
    let make = |invalid| {
        Mikui::new()
            .child(Button::new("Go").invalid(invalid))
            .child(Button::new("Go").size(ButtonSize::Inline).invalid(invalid))
    };
    let valid = render(&page, make(false));
    let invalid = render(&page, make(true));
    let read = |wrapper: &Element, at| {
        let button: Element = wrapper
            .query_selector_all(".btn")
            .unwrap()
            .item(at)
            .unwrap()
            .unchecked_into();
        (
            button.has_attribute("aria-invalid"),
            css(&button, "border-top-color"),
            css(&button, "box-shadow"),
        )
    };
    for at in 0..2 {
        let (says, border, shadow) = read(&invalid, at);
        assert!(says, "{at}");
        assert_eq!((false, border, shadow), read(&valid, at), "{at}");
    }
}

#[wasm_bindgen_test]
fn a_live_update_keeps_what_a_button_says_about_itself() {
    let host = document().create_element("div").unwrap();
    host.set_id("app");
    document().body().unwrap().append_child(&host).unwrap();
    let app = mikui_web::Mikui::new().unwrap();
    host.remove_attribute("id").unwrap();
    let group = ButtonGroup::new()
        .input(TextField::new("Ada"))
        .child(Button::new("Keep").size(ButtonSize::Sm).invalid(true))
        .child(Button::new("Plain").size(ButtonSize::Sm));
    let mount = app.child(Field::new("Name", group)).mount().unwrap();
    let find = |label: &str| {
        let all = mount.root().query_selector_all(".btn").unwrap();
        (0..all.length())
            .map(|at| all.item(at).unwrap().unchecked_into::<Element>())
            .find(|button| button.text_content().as_deref() == Some(label))
            .unwrap()
    };
    let says = |label| find(label).get_attribute("aria-invalid");
    let field = mount
        .tree()
        .nodes()
        .find(|node| {
            matches!(
                mount.tree().field_slot(node.id),
                Some(mikui_runtime::FieldSlot::Field { .. })
            )
        })
        .unwrap()
        .id;
    for errors in [vec!["Required"], vec![]] {
        mount.set_field_errors(field, errors).unwrap();
        assert_eq!(says("Keep").as_deref(), Some("true"));
        assert_eq!(says("Plain"), None);
    }

    let root = mount.tree().root();
    for (label, invalid) in [("Added", true), ("Fine", false)] {
        let button = Button::new(label).size(ButtonSize::Sm).invalid(invalid);
        mount.insert_child(root, None, button).unwrap();
        assert_eq!(says(label).as_deref(), invalid.then_some("true"), "{label}");
    }
    let added = mount
        .tree()
        .nodes()
        .find(|node| matches!(&node.kind, NodeKind::Button(b) if b.label == "Added"))
        .unwrap()
        .id;
    mount.set_button_state(added, "Added", true).unwrap();
    assert_eq!(says("Added").as_deref(), Some("true"));
    host.remove();
}

#[wasm_bindgen_test]
fn a_focused_invalid_breadcrumb_link_with_a_size_keeps_its_border_and_ring() {
    let page = Page::new("", &format!("{RED}{STILL}"));
    let link = Button::new("Docs")
        .variant(ButtonVariant::Link)
        .size(ButtonSize::Default)
        .link("#x")
        .invalid(true);
    let crumbs = Breadcrumb::list().control(link).page("Now");
    let wrapper = render(&page, Mikui::new().child(crumbs));
    let link: HtmlElement = wrapper
        .query_selector("a.btn-link")
        .unwrap()
        .unwrap()
        .unchecked_into();
    let (border, ring) = invalid_look(&page, "link", false, true);
    link.focus().unwrap();
    assert!(link.matches(":focus-visible").unwrap());
    assert_eq!(css(&link, "border-top-color"), border);
    assert_eq!(css(&link, "box-shadow"), ring);
    assert_eq!(css(&link, "outline-style"), "auto");
}

#[wasm_bindgen_test]
fn an_icon_that_keeps_the_text_s_padding_names_no_side() {
    use mikui_core::components::ButtonIconPosition::{End, Start};
    let page = Page::new("", STILL);
    for dir in ["ltr", "rtl"] {
        page.0.set_attribute("dir", dir).unwrap();
        for size in [ButtonSize::Xs, ButtonSize::Sm, ButtonSize::Default] {
            for (position, link) in [(Start, false), (End, false), (Start, true), (End, true)] {
                let make = || {
                    let button = Button::new("Go").size(size);
                    if link {
                        button.link("#x")
                    } else {
                        button
                    }
                };
                let icon = || mikui_core::components::icon::glyph::check_document();
                let wrapper = render(
                    &page,
                    Mikui::new()
                        .child(make())
                        .child(make().icon(position, icon()))
                        .child(make().icon(position, icon()).keep_text_padding()),
                );
                let all = wrapper.query_selector_all(".btn").unwrap();
                let item = |at| all.item(at).unwrap().unchecked_into::<Element>();
                let (text, near, full) = (item(0), item(1), item(2));
                let at = format!("{dir} {size:?} {position:?} link={link}");
                assert!(
                    full.query_selector("[data-icon]").unwrap().is_none(),
                    "{at}"
                );
                for side in ["padding-left", "padding-right"] {
                    assert_eq!(css(&full, side), css(&text, side), "{at} {side}");
                }
                assert_ne!(
                    ["padding-left", "padding-right"].map(|side| css(&near, side)),
                    ["padding-left", "padding-right"].map(|side| css(&text, side)),
                    "{at}"
                );
                let svg = |button: &Element| button.query_selector("svg").unwrap().unwrap();
                for property in ["width", "height", "flex-shrink", "pointer-events"] {
                    assert_eq!(
                        css(&svg(&full), property),
                        css(&svg(&near), property),
                        "{at} {property}"
                    );
                }
                wrapper.remove();
            }
        }
    }
}

#[wasm_bindgen_test]
fn a_group_of_groups_is_spaced_and_joins_only_inner_edges() {
    use mikui_core::components::ButtonGroupOrientation;

    let button = |label: &'static str| {
        Button::new(label)
            .variant(ButtonVariant::Outline)
            .size(ButtonSize::Default)
    };
    let inner = |labels: &[&'static str]| {
        labels.iter().fold(ButtonGroup::new(), |group, &label| {
            group.child(button(label))
        })
    };
    let page = Page::new("", STILL);
    for (dir, vertical) in [("ltr", false), ("rtl", false), ("ltr", true), ("rtl", true)] {
        page.0.set_attribute("dir", dir).unwrap();
        let orientation = if vertical {
            ButtonGroupOrientation::Vertical
        } else {
            ButtonGroupOrientation::Horizontal
        };
        let outer = ButtonGroup::new()
            .orientation(orientation)
            .child(inner(&["a"]))
            .child(inner(&["a long label", "c"]));
        let wrapper = render(&page, Mikui::new().child(outer));
        let groups = wrapper
            .query_selector_all("[data-slot=button-group] > [data-slot=button-group]")
            .unwrap();
        let group = |at| groups.item(at).unwrap().unchecked_into::<Element>();
        let (first, second) = (group(0), group(1));
        let outer = first.parent_element().unwrap();
        let at = format!("{dir} vertical={vertical}");
        assert_eq!(css(&outer, "row-gap"), "8px", "{at}");
        assert_eq!(css(&outer, "column-gap"), "8px", "{at}");
        assert_eq!(css(&second, "column-gap"), "normal", "{at}");
        assert_eq!(second.get_attribute("role").as_deref(), Some("group"));

        let all = wrapper.query_selector_all("button").unwrap();
        let rect = |element: &Element| element.get_bounding_client_rect();
        let (one, two) = (rect(&first), rect(&second));
        let space = match (vertical, dir) {
            (true, _) => two.top() - one.bottom(),
            (false, "ltr") => two.left() - one.right(),
            _ => one.left() - two.right(),
        };
        assert_eq!(space, 8.0, "{at}");
        if vertical {
            // An inner group keeps its own width.
            assert!(one.width() < two.width(), "{at}");
        }
        let corners = |i: u32| {
            let button = all.item(i).unwrap().unchecked_into::<Element>();
            CORNERS.map(|corner| css(&button, corner) != "0px")
        };
        assert_eq!(corners(0), [true; 4], "{at}");
        let start = [true, false, false, true];
        let end = [false, true, true, false];
        let (near, far) = if dir == "ltr" {
            (start, end)
        } else {
            (end, start)
        };
        assert_eq!([corners(1), corners(2)], [near, far], "{at}");
        wrapper.remove();
    }
}

#[wasm_bindgen_test]
fn tab_reaches_every_button_of_a_group_of_groups_in_order() {
    let host = document().create_element("div").unwrap();
    host.set_id("app");
    document().body().unwrap().append_child(&host).unwrap();
    let app = mikui_web::Mikui::new().unwrap();
    host.remove_attribute("id").unwrap();
    let inner = |labels: &[&'static str]| {
        labels.iter().fold(ButtonGroup::new(), |group, &label| {
            group.child(Button::new(label).on_press(|| {}))
        })
    };
    let outer = ButtonGroup::new()
        .child(inner(&["a"]))
        .child(inner(&["b", "c"]));
    let mount = app.child(outer).mount().unwrap();
    let all = mount.root().query_selector_all("button").unwrap();
    let labels: Vec<_> = (0..all.length())
        .map(|at| all.item(at).unwrap().unchecked_into::<HtmlElement>())
        .inspect(|button| assert_eq!(button.tab_index(), 0))
        .map(|button| button.text_content().unwrap())
        .collect();
    assert_eq!(labels, ["a", "b", "c"]);
    host.remove();
}

#[wasm_bindgen_test]
fn a_taller_group_stretches_only_what_has_no_size() {
    use mikui_core::components::View;
    let rows = ".flex { display: flex } .tall { height: 80px }";
    let page = Page::new("", &format!("{STILL}{rows}"));
    let small = || Button::new("Go").size(ButtonSize::Xs);
    let plain = || Button::new("Go");
    let nested = ButtonGroup::new()
        .child(ButtonGroup::new().child(small()).child(plain()))
        .child(ButtonGroup::new().child(Button::new("Go").size(ButtonSize::Lg)));
    let beside = View::new()
        .class("flex")
        .child(
            ButtonGroup::new()
                .child(small())
                .child(plain())
                .input(TextField::new("x")),
        )
        .child(View::new().class("tall"));
    let wrapper = render(&page, Mikui::new().child(nested).child(beside));
    let all = wrapper.query_selector_all("button").unwrap();
    let heights: Vec<_> = (0..all.length())
        .map(|i| all.item(i).unwrap().unchecked_into::<Element>())
        .map(|e| e.get_bounding_client_rect().height())
        .collect();
    assert_eq!(heights, [24.0, 36.0, 36.0, 24.0, 80.0]);
    // The Input's rules follow the window's width: read it at two of them.
    // The reference's Input has `h-8`, 32px, at both.
    for width in [700, 1200] {
        let frame: web_sys::HtmlIFrameElement = document()
            .create_element("iframe")
            .unwrap()
            .unchecked_into();
        frame.set_width(&width.to_string());
        document().body().unwrap().append_child(&frame).unwrap();
        let inner = frame.content_document().unwrap();
        let body = inner.body().unwrap();
        let style = inner.create_element("style").unwrap();
        style.set_text_content(Some(&format!("{DEFAULT_COMPONENT_CSS}{rows}")));
        body.append_child(&style).unwrap();
        body.set_attribute("data-mikui-root", "").unwrap();
        let copy = inner.import_node_with_deep(&wrapper, true).unwrap();
        body.append_child(&copy).unwrap();
        let input = body.query_selector("input").unwrap().unwrap();
        assert_eq!(input.get_bounding_client_rect().height(), 32.0, "{width}");
        frame.remove();
    }
}
