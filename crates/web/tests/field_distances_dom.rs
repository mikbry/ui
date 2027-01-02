#![cfg(target_arch = "wasm32")]
//! The distances around a Field description in the DOM.
//!
//! `wasm-pack test --headless --chrome crates/web`.

use std::{cell::RefCell, rc::Rc};

use mikui_core::components::{
    Checkbox, Field, FieldGroup, FieldSet, Mikui, RadioGroup, RangeSlider, Text, TextField, View,
};
use mikui_runtime::FieldSlot;
use mikui_web::render::{render_tree, WebRendererRegistry};
use mikui_web::utils::document;
use wasm_bindgen::JsCast;
use wasm_bindgen_test::*;
use web_sys::Element;

wasm_bindgen_test_configure!(run_in_browser);

/// The layout utilities of the recipes, which a page brings itself.
const UTILITIES: &str = ".flex{display:flex}.flex-col{flex-direction:column}\
    .flex-wrap{flex-wrap:wrap}.items-center{align-items:center}.gap-1{gap:4px}\
    .gap-2{gap:8px}.gap-3{gap:12px}.gap-4{gap:16px}.gap-5{gap:20px}";

/// A page's reset stands below the library's rules, as the reference's does.
const RESET: &str = "@layer reset { p { margin: 0; } }";

// The expected numbers come from the classes of the reference's Field: `mb-1.5`
// on the legend, and `last:mt-0`, `nth-last-2:-mt-1` and, after a legend of
// variant `legend`, `-mt-1.5` on the description.

fn fields() -> FieldGroup {
    FieldGroup::new().child(Field::new("Name", TextField::new("")))
}

fn set(class: &str, set: FieldSet) -> View {
    View::new().class(class).child(set)
}

fn field(class: &str, field: Field) -> View {
    View::new().class(class).child(field)
}

fn app() -> Mikui {
    let named = || Field::new("Name", TextField::new("")).description("d");
    let linked = || Field::new("Name", TextField::new("")).description_link("p", "l", "#");
    Mikui::new()
        .child(set("legend", FieldSet::new("L", fields()).description("d")))
        .child(set(
            "compact",
            FieldSet::new("L", fields())
                .compact_legend(true)
                .description("d"),
        ))
        .child(set("bare", FieldSet::new("L", fields())))
        .child(set(
            "checkboxes",
            FieldSet::new(
                "L",
                FieldGroup::new()
                    .compact()
                    .child(Field::new("c", Checkbox::new())),
            )
            .description("d"),
        ))
        .child(set(
            "radios",
            FieldSet::new(
                "L",
                FieldGroup::new().content(RadioGroup::new().option("a").option("b")),
            )
            .description("d"),
        ))
        .child(set(
            "linked-set",
            FieldSet::new("L", fields()).description_link("p", "l", "#"),
        ))
        .child(field("last", named()))
        .child(field("second-last", named().errors(["e"])))
        .child(field("linked-last", linked()))
        .child(field("linked-second-last", linked().errors(["e"])))
        .child(View::new().class("range").child(
            RangeSlider::new("Price Range", [20., 80.]).description(|[a, b]| format!("{a} - {b}")),
        ))
}

fn mount() -> Element {
    render(app(), RESET)
}

fn render(app: Mikui, reset: &str) -> Element {
    let host = document().create_element("div").unwrap();
    let style = document().create_element("style").unwrap();
    style.set_text_content(Some(&format!(
        "{reset}\n{}\n{UTILITIES}",
        include_str!("../styles.css")
    )));
    host.append_child(&style).unwrap();
    let (tree, _) = app.into_parts();
    let owner = Rc::new(RefCell::new(tree));
    let root = render_tree(
        &owner.borrow(),
        &document(),
        &WebRendererRegistry::with_defaults(),
        "",
        &owner,
    )
    .unwrap();
    host.append_child(&root).unwrap();
    document().body().unwrap().append_child(&host).unwrap();
    host
}

fn find(host: &Element, selector: &str) -> Element {
    host.query_selector(selector).unwrap().expect(selector)
}

/// From the bottom of `above` to the top of `below`.
fn distance(above: &Element, below: &Element) -> f64 {
    let (above, below) = (
        above.get_bounding_client_rect(),
        below.get_bounding_client_rect(),
    );
    ((below.top() - above.bottom()) * 10.).round() / 10.
}

fn computed(element: &Element, name: &str) -> String {
    web_sys::window()
        .unwrap()
        .get_computed_style(element)
        .unwrap()
        .unwrap()
        .get_property_value(name)
        .unwrap()
}

/// The distance from what stands before `element`, less the gap of its parent.
fn beside_the_gap(element: &Element) -> f64 {
    let gap = computed(&element.parent_element().unwrap(), "row-gap");
    let gap: f64 = gap.trim_end_matches("px").parse().unwrap();
    assert!(gap > 0.);
    distance(&element.previous_element_sibling().unwrap(), element) - gap
}

#[wasm_bindgen_test]
fn a_legend_has_its_own_distance_to_what_follows() {
    let host = mount();
    for (class, below, expected) in [
        ("legend", "[data-slot=field-description]", 0.),
        ("compact", "[data-slot=field-description]", 2.),
        ("bare", "[data-slot=field-group]", 6.),
        ("linked-set", "legend + *", 0.),
    ] {
        let legend = find(&host, &format!(".{class} legend"));
        let below = find(&host, &format!(".{class} {below}"));
        assert_eq!(distance(&legend, &below), expected, "{class}");
    }
    host.remove();
}

#[wasm_bindgen_test]
fn only_a_checkbox_or_radio_group_brings_the_sets_parts_nearer() {
    let host = mount();
    for (class, expected) in [
        ("legend", 16.),
        ("compact", 16.),
        ("checkboxes", 12.),
        ("radios", 12.),
    ] {
        let description = find(&host, &format!(".{class} [data-slot=field-description]"));
        let group = description.next_element_sibling().unwrap();
        assert_eq!(distance(&description, &group), expected, "{class}");
    }
    host.remove();
}

#[wasm_bindgen_test]
fn a_description_stands_by_its_place_among_the_parts() {
    let host = mount();
    let text = "[data-slot=field-description]";
    for (class, selector, expected) in [
        ("last", text.to_string(), 0.),
        ("second-last", text.to_string(), -4.),
        // The row of a text and its link stands where the description would.
        ("linked-last", format!("div:has(> {text})"), 0.),
        ("linked-second-last", format!("div:has(> {text})"), -4.),
    ] {
        let description = find(&host, &format!(".{class} {selector}"));
        assert_eq!(beside_the_gap(&description), expected, "{class}");
    }
    // The text in that row does not move against its link.
    let prefix = find(&host, &format!(".linked-second-last {text}"));
    assert_eq!(computed(&prefix, "margin-top"), "0px");
    host.remove();
}

/// A paragraph brings the browser's margins where no reset takes them.
#[wasm_bindgen_test]
fn a_description_has_no_margin_of_the_browsers_without_a_reset() {
    let compact = set(
        "compact",
        FieldSet::new("L", fields())
            .compact_legend(true)
            .description("d"),
    );
    // No builder ends a set or a group with its description: mark one by hand,
    // outside any Field, whose own reset would cover it.
    let mut app = Mikui::new().child(compact).child(
        View::new()
            .class("ending")
            .child(Text::new("a"))
            .child(Text::new("d")),
    );
    let tree = app.tree_mut();
    let ending = tree.get(tree.root()).unwrap().children[1];
    let last = tree.get(ending).unwrap().children[1];
    tree.set_field_slot(ending, FieldSlot::Group);
    tree.set_field_slot(last, FieldSlot::Description);
    let host = render(app, "");
    let compact = find(&host, ".compact [data-slot=field-description]");
    assert_eq!(computed(&compact, "margin-bottom"), "0px");
    let last = find(&host, ".ending > [data-slot=field-description]");
    assert_eq!(computed(&last, "margin-top"), "0px");
    host.remove();
}

#[wasm_bindgen_test]
fn a_range_sliders_description_stands_close_under_its_title() {
    let host = mount();
    let row = find(&host, ".range [role=group] > div");
    let title = row.first_element_child().unwrap();
    let description = row.last_element_child().unwrap();
    assert_eq!(description.text_content().unwrap(), "20 - 80");
    // The reference: the Field's `gap-2` and `-mt-1`, then `gap-2` and `mt-2`.
    assert_eq!(distance(&title, &description), 4.);
    let slider: Element = row.next_element_sibling().unwrap().unchecked_into();
    assert_eq!(distance(&description, &slider), 16.);
    host.remove();
}
