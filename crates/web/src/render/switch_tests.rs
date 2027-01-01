use super::live_view::Output;
use super::{render_tree, view_geometry::project, WebRendererRegistry};
use mikui_core::components::{Checkbox, Field, Mikui, Skeleton, Switch, SwitchSize};
use mikui_runtime::{AppTree, NodeId, NodeKind};
use mikui_style::element::PaintMotion;
use mikui_style::measured::shadcn_nova::switch::{root_height, root_width, Size};
use std::{cell::RefCell, rc::Rc};
use wasm_bindgen::JsCast;
use wasm_bindgen_test::wasm_bindgen_test;
use web_sys::{Element, HtmlElement, HtmlInputElement};

/// The control has the measured box of `size`, to the sixty-fourth of a pixel
/// that layout snaps to.
fn assert_size(input: &Element, size: Size) {
    for (name, measured) in [("width", root_width(size)), ("height", root_height(size))] {
        let found = computed(input, "", name);
        let pixels: f32 = found.trim_end_matches("px").parse().unwrap();
        assert!((pixels - measured).abs() <= 1. / 64., "{name}: {found}");
    }
}

fn opacity(element: &Element) -> f32 {
    computed(element, "", "opacity").parse().unwrap()
}

struct Page {
    host: Element,
    wrapper: Element,
    tree: Rc<RefCell<AppTree>>,
    nodes: Vec<NodeId>,
}

impl Drop for Page {
    fn drop(&mut self) {
        super::windowed::dispose_windowed_collections(&self.wrapper);
        self.host.remove();
    }
}

impl Page {
    /// `css` comes before the library's sheet, so it never wins by order.
    fn new(app: Mikui, css: &str) -> Self {
        Self::with_opacity(app, css, 1.)
    }

    /// As `new`, with `opacity` on the first node before it is rendered.
    fn with_opacity(app: Mikui, css: &str, opacity: f32) -> Self {
        let (mut tree, _) = app.into_parts();
        let nodes = tree.get(tree.root()).unwrap().children.clone();
        if let Some(&first) = nodes.first() {
            tree.set_opacity(first, opacity);
        }
        let tree = Rc::new(RefCell::new(tree));
        let doc = crate::utils::document();
        let host = doc.create_element("div").unwrap();
        let style = doc.create_element("style").unwrap();
        style.set_text_content(Some(&format!(
            "{css}{}*, *::before {{ transition: none !important; }}",
            crate::DEFAULT_COMPONENT_CSS
        )));
        host.append_child(&style).unwrap();
        let wrapper = render_tree(
            &tree.borrow(),
            &doc,
            &WebRendererRegistry::with_defaults(),
            "",
            &tree,
        )
        .unwrap();
        host.append_child(&wrapper).unwrap();
        doc.body().unwrap().append_child(&host).unwrap();
        Self {
            host,
            wrapper,
            tree,
            nodes,
        }
    }

    fn element(&self, index: usize) -> Element {
        self.wrapper.children().item(index as u32).unwrap()
    }

    fn prop(&self, index: usize, name: &str) -> serde_json::Value {
        let tree = self.tree.borrow();
        match &tree.get(self.nodes[index]).unwrap().kind {
            NodeKind::Custom { props, .. } => props[name].clone(),
            other => panic!("not a custom node: {other:?}"),
        }
    }
}

fn computed(element: &Element, pseudo: &str, name: &str) -> String {
    web_sys::window()
        .unwrap()
        .get_computed_style_with_pseudo_elt(element, pseudo)
        .unwrap()
        .unwrap()
        .get_property_value(name)
        .unwrap()
}

fn inline(element: &Element, name: &str) -> String {
    element
        .unchecked_ref::<HtmlElement>()
        .style()
        .get_property_value(name)
        .unwrap()
}

#[wasm_bindgen_test]
fn the_control_is_its_own_element_until_it_has_a_text() {
    if web_sys::window().is_none() {
        return;
    }
    let page = Page::new(
        Mikui::new()
            .child(Switch::new().id("wifi").aria_label("Wifi").class("probe"))
            .child(
                Switch::new()
                    .size(SwitchSize::Sm)
                    .checked(true)
                    .disabled(true)
                    .invalid(true)
                    .label("Sync")
                    .class("probe"),
            ),
        "",
    );
    let bare = page.element(0);
    assert_eq!(bare.tag_name(), "INPUT");
    for (name, value) in [
        ("type", Some("checkbox")),
        ("role", Some("switch")),
        ("class", Some("switch probe")),
        ("data-size", Some("default")),
        ("id", Some("wifi")),
        ("aria-label", Some("Wifi")),
        ("aria-invalid", None),
        ("disabled", None),
    ] {
        assert_eq!(bare.get_attribute(name).as_deref(), value, "{name}");
    }
    assert_size(&bare, Size::Default);

    let labelled = page.element(1);
    assert_eq!(labelled.tag_name(), "LABEL");
    assert_eq!(labelled.class_name(), "toggle probe");
    assert_eq!(labelled.text_content().as_deref(), Some("Sync"));
    let input = labelled.query_selector("input").unwrap().unwrap();
    assert_eq!(input.class_name(), "switch");
    assert_eq!(input.get_attribute("data-size").as_deref(), Some("sm"));
    assert_eq!(input.get_attribute("aria-invalid").as_deref(), Some("true"));
    assert!(input.has_attribute("disabled"));
    assert!(input.unchecked_ref::<HtmlInputElement>().checked());
    assert_size(&input, Size::Sm);
    assert!(opacity(&input) < 1., "a disabled control is dimmed");
}

#[wasm_bindgen_test]
fn a_click_on_the_control_or_its_text_toggles_once() {
    if web_sys::window().is_none() {
        return;
    }
    let heard = Rc::new(RefCell::new(Vec::new()));
    let log = |heard: &Rc<RefCell<Vec<bool>>>| {
        let heard = heard.clone();
        move |on| heard.borrow_mut().push(on)
    };
    let page = Page::new(
        Mikui::new()
            .child(Switch::new().on_change(log(&heard)))
            .child(Switch::new().label("Sync").on_change(log(&heard)))
            .child(Switch::new().disabled(true).on_change(log(&heard))),
        "",
    );
    page.element(0).unchecked_into::<HtmlElement>().click();
    page.element(1)
        .query_selector(".toggle-label")
        .unwrap()
        .unwrap()
        .unchecked_into::<HtmlElement>()
        .click();
    page.element(2).unchecked_into::<HtmlElement>().click();
    assert_eq!(*heard.borrow(), [true, true]);
    for (index, on) in [(0, true), (1, true), (2, false)] {
        assert_eq!(page.prop(index, "checked"), on, "switch {index}");
    }
}

/// The dim of a disabled control multiplies with the node's opacity, at the
/// first render and on both live paths, and nothing stays behind at 1.
#[wasm_bindgen_test]
fn a_disabled_control_stays_dimmed_as_its_opacity_changes() {
    if web_sys::window().is_none() {
        return;
    }
    let page = Page::new(Mikui::new().child(Switch::new().disabled(true)), "");
    let input = page.element(0);
    let node = page.nodes[0];
    let output = {
        let tree = page.tree.borrow();
        Output::mount(&tree, &page.tree, node, &input, node).unwrap()
    };
    let dim = opacity(&input);
    assert!(dim < 1., "a disabled control is dimmed");
    let assert_dimmed = |value: Option<f32>| {
        let wanted = dim * value.unwrap_or(1.);
        assert!((opacity(&input) - wanted).abs() < 1e-4, "at {value:?}");
        let stored = value.map_or(String::new(), |value| value.to_string());
        assert_eq!(inline(&input, "--mikui-node-opacity"), stored);
        assert_eq!(inline(&input, "opacity").is_empty(), value.is_none());
    };
    assert_dimmed(None);

    for value in [0.6, 0.5] {
        page.tree.borrow_mut().set_opacity(node, value);
        output.sync(&page.tree.borrow()).unwrap();
        assert_dimmed(Some(value));
    }
    page.tree.borrow_mut().set_opacity(node, 1.);
    output.sync(&page.tree.borrow()).unwrap();
    assert_dimmed(None);

    let frame = |opacity| PaintMotion {
        opacity,
        ..Default::default()
    };
    page.tree.borrow_mut().set_presentation(node, frame(0.6));
    project(&page.tree.borrow(), node, &input).unwrap();
    assert_dimmed(Some(0.6));
    page.tree.borrow_mut().set_presentation(node, frame(1.));
    project(&page.tree.borrow(), node, &input).unwrap();
    assert_dimmed(None);

    // A frame's opacity and the node's own multiply.
    page.tree.borrow_mut().set_opacity(node, 0.5);
    page.tree.borrow_mut().set_presentation(node, frame(0.6));
    project(&page.tree.borrow(), node, &input).unwrap();
    assert_dimmed(Some(0.5 * 0.6));

    // The first render, of a node that already has an opacity.
    let first = Page::with_opacity(Mikui::new().child(Switch::new().disabled(true)), "", 0.6);
    let control = first.element(0);
    assert!((opacity(&control) - dim * 0.6).abs() < 1e-4, "first render");
    assert_eq!(inline(&control, "--mikui-node-opacity"), "0.6");
}

#[wasm_bindgen_test]
fn a_skeleton_pulses_around_its_live_opacity() {
    if web_sys::window().is_none() {
        return;
    }
    let page = Page::new(
        Mikui::new().child(Skeleton::new().width(10.).height(10.)),
        "",
    );
    let element = page.element(0);
    let node = page.nodes[0];
    let output = {
        let tree = page.tree.borrow();
        Output::mount(&tree, &page.tree, node, &element, node).unwrap()
    };
    // The opacity at the start and in the middle of one pulse.
    let pulse = js_sys::Function::new_with_args(
        "element",
        "const [a] = element.getAnimations(); a.pause(); \
         return [0, 1000].map(t => { a.currentTime = t; \
         return getComputedStyle(element).opacity; }).join(' ');",
    );
    let read = || -> Vec<f32> {
        let text = pulse
            .call1(&wasm_bindgen::JsValue::NULL, &element)
            .unwrap()
            .as_string()
            .unwrap();
        text.split(' ')
            .map(|value| value.parse().unwrap())
            .collect()
    };
    let resting = read();
    assert_eq!(resting[0], 1.);
    assert!(resting[1] < 1., "the pulse changes the opacity");
    for value in [0.6, 1.] {
        page.tree.borrow_mut().set_opacity(node, 0.8);
        output.sync(&page.tree.borrow()).unwrap();
        page.tree.borrow_mut().set_opacity(node, value);
        output.sync(&page.tree.borrow()).unwrap();
        for (found, rest) in read().iter().zip(&resting) {
            assert!((found - value * rest).abs() < 1e-4, "{found} at {value}");
        }
    }
    assert!(inline(&element, "opacity").is_empty());
    assert!(inline(&element, "--mikui-node-opacity").is_empty());
}

#[wasm_bindgen_test]
fn a_class_of_the_application_wins_over_the_generated_rules() {
    if web_sys::window().is_none() {
        return;
    }
    let page = Page::new(
        Mikui::new()
            .child(Switch::new().checked(true).class("probe opacity-50"))
            .child(Switch::new().disabled(true).class("opacity-50")),
        ".probe { width: 64px; background-color: rgb(1, 2, 3); } \
         .opacity-50 { opacity: 0.25; }",
    );
    let first = page.element(0);
    assert_eq!(computed(&first, "", "width"), "64px");
    assert_eq!(computed(&first, "", "background-color"), "rgb(1, 2, 3)");
    assert_eq!(computed(&first, "", "opacity"), "0.25");
    assert_eq!(computed(&page.element(1), "", "opacity"), "0.25");
}

/// A card looks the same around a Checkbox and around a Switch.
#[wasm_bindgen_test]
fn one_set_of_card_rules_dresses_both_controls() {
    if web_sys::window().is_none() {
        return;
    }
    let page = Page::new(Mikui::new(), "");
    let card = |control: &str| {
        page.wrapper.set_inner_html(&format!(
            "<div data-mikui-root><label class=\"field-option\">{control}<span>Text</span></label></div>"
        ));
        let label = find(&page.wrapper, "label");
        [
            "padding-top",
            "border-top-width",
            "border-top-color",
            "border-top-left-radius",
            "background-color",
            "cursor",
        ]
        .map(|property| computed(&label, "", property))
    };
    for state in ["", "checked", "disabled", "checked disabled"] {
        let checkbox = card(&format!(
            "<input type=\"checkbox\" class=\"checkbox\" {state}>"
        ));
        let switch = card(&format!(
            "<input type=\"checkbox\" role=\"switch\" class=\"switch\" {state}>"
        ));
        assert_eq!(checkbox, switch, "{state}");
        assert_eq!(checkbox[0], "10px", "{state}");
    }
}

fn find(element: &Element, selector: &str) -> HtmlElement {
    element
        .query_selector(selector)
        .unwrap()
        .unwrap_or_else(|| panic!("no {selector}"))
        .unchecked_into()
}

fn card(control: impl Into<mikui_core::components::field::FieldControl>) -> Field {
    Field::new("Title", control)
        .description("Description")
        .choice_card()
}

#[wasm_bindgen_test]
fn a_choice_card_is_one_label_named_by_its_title() {
    if web_sys::window().is_none() {
        return;
    }
    let page = Page::new(
        Mikui::new()
            .child(card(Switch::new().label("Own")))
            .child(card(Checkbox::new())),
        "",
    );
    for index in 0..2 {
        let label = page.element(index);
        assert_eq!(label.tag_name(), "LABEL");
        assert!(label.query_selector("label").unwrap().is_none());
        let input = find(&label, "input");
        for (attribute, part, text) in [
            ("aria-labelledby", "field-label", "Title"),
            ("aria-describedby", "field-description", "Description"),
        ] {
            let found = find(&label, &format!("[data-slot={part}]"));
            assert_eq!(found.text_content().as_deref(), Some(text));
            assert_eq!(input.get_attribute(attribute), Some(found.id()));
        }
    }
}

/// As [`mikui_runtime::AccessSemantics`] says it: the caption goes first.
#[wasm_bindgen_test]
fn the_caption_of_a_field_names_a_switch_that_has_a_name_of_its_own() {
    if web_sys::window().is_none() {
        return;
    }
    let named = || Switch::new().aria_label("Own");
    let page = Page::new(
        Mikui::new()
            .child(Field::new("Caption", named()))
            .child(named()),
        "",
    );
    let field = page.element(0);
    let input = find(&field, "input");
    assert_eq!(input.get_attribute("aria-label"), None);
    let caption = find(&field, "label[data-slot=field-label]");
    assert_eq!(caption.text_content().as_deref(), Some("Caption"));
    assert_eq!(caption.get_attribute("for"), Some(input.id()));
    let alone = page.element(1);
    assert_eq!(alone.get_attribute("aria-label").as_deref(), Some("Own"));
}

/// Two `<label>`s would name it "Caption Own".
#[wasm_bindgen_test]
fn the_caption_of_a_field_alone_names_a_switch_with_a_label_of_its_own() {
    if web_sys::window().is_none() {
        return;
    }
    let labelled = || Switch::new().label("Own");
    let page = Page::new(
        Mikui::new()
            .child(Field::new("Caption", labelled()))
            .child(labelled()),
        "",
    );
    let field = page.element(0);
    let input = find(&field, "input");
    let caption = find(&field, "label[data-slot=field-label]");
    assert_eq!(caption.text_content().as_deref(), Some("Caption"));
    assert_eq!(input.get_attribute("aria-labelledby"), Some(caption.id()));
    let own = find(&field, ".toggle-label");
    assert_eq!(own.text_content().as_deref(), Some("Own"));
    let input: HtmlInputElement = input.unchecked_into();
    for (label, checked) in [(caption, true), (own, false)] {
        label.click();
        assert_eq!(input.checked(), checked);
    }
    let alone = find(&page.element(1), "input");
    assert_eq!(alone.get_attribute("aria-labelledby"), None);
}

#[wasm_bindgen_test]
fn a_press_anywhere_on_a_choice_card_toggles_once() {
    if web_sys::window().is_none() {
        return;
    }
    for disabled in [false, true] {
        let seen = Rc::new(RefCell::new(Vec::new()));
        let seen_in = Rc::clone(&seen);
        let page = Page::new(
            Mikui::new().child(
                card(Switch::new().on_change(move |value| seen_in.borrow_mut().push(value)))
                    .disabled(disabled),
            ),
            "",
        );
        let label = page.element(0);
        let input: HtmlInputElement = find(&label, "input").unchecked_into();
        for target in [
            find(&label, "[data-slot=field-label]"),
            find(&label, "[data-slot=field-description]"),
            label.clone().unchecked_into(),
            input.clone().unchecked_into(),
        ] {
            target.click();
        }
        let expected: &[bool] = if disabled {
            &[]
        } else {
            &[true, false, true, false]
        };
        assert_eq!(*seen.borrow(), expected);
        assert!(!input.checked());
    }
}

#[wasm_bindgen_test]
fn keyboard_focus_rings_the_card_and_the_switch() {
    if web_sys::window().is_none() {
        return;
    }
    let page = Page::new(
        Mikui::new()
            .child(card(Switch::new()))
            .child(card(Switch::new()).disabled(true)),
        "",
    );
    page.wrapper.set_attribute("data-mikui-root", "").unwrap();
    let label = page.element(0);
    let input = find(&label, "input");
    assert_eq!(computed(&label, "", "box-shadow"), "none");
    input.focus().unwrap();
    assert!(input.matches(":focus-visible").unwrap());
    assert_ne!(computed(&label, "", "box-shadow"), "none");
    assert_ne!(computed(&input, "", "box-shadow"), "none");

    let disabled = find(&page.element(1), "input");
    disabled.focus().unwrap();
    assert!(!disabled.matches(":focus").unwrap());
}
