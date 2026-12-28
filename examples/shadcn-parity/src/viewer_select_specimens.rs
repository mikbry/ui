//! Every combination of the Select for `measured/`: closed triggers, lists to
//! open, and the one list whose position is measured. It is not an example: no
//! viewer list names it.
use mikui_core::components::{Field, Select, SelectOption, View};

const FRUITS: [(&str, &str); 3] = [
    ("apple", "Apple"),
    ("banana", "Banana"),
    ("grapes", "Grapes"),
];
const VEGETABLES: [(&str, &str); 2] = [("carrot", "Carrot"), ("broccoli", "Broccoli")];
const LONG: usize = 40;
const FLAGS: [(&str, bool); 2] = [("false", false), ("true", true)];

/// The data attributes of a specimen, and its Select.
type Specimen = (Vec<(&'static str, String)>, Select);

/// A trigger's specimen, and whether it stands in an invalid `Field`.
type Trigger = (Specimen, bool);

fn entries(long: bool) -> Select {
    let option =
        |(value, label): (&str, &str)| SelectOption::new(value, label).disabled(value == "grapes");
    let select = Select::new().placeholder("Choose one");
    if long {
        // One group without a heading, as the reference has it.
        select.group(
            "",
            (0..LONG).map(|i| SelectOption::new(format!("n{i}"), format!("Number {}", i + 1))),
        )
    } else {
        select
            .group("Fruits", FRUITS.map(option))
            .separator()
            .group("Vegetables", VEGETABLES.map(option))
    }
}

/// The ids, names and order of the reference's page.
fn specimen(data: Vec<(&'static str, String)>, select: Select) -> Specimen {
    let name = data
        .iter()
        .map(|(_, value)| value.as_str())
        .collect::<Vec<_>>()
        .join(" ");
    let select = select.aria_label(name.clone()).id(name.replace(' ', "-"));
    (data, select)
}

fn triggers() -> Vec<Trigger> {
    let mut list = Vec::new();
    for (size, small) in [("default", false), ("sm", true)] {
        for (value, chosen) in [("chosen", true), ("placeholder", false)] {
            for (disabled_name, disabled) in FLAGS {
                for (invalid_name, invalid) in FLAGS {
                    // A `Field` passes its invalid state on to the control, so a
                    // valid trigger in an invalid field cannot be built.
                    for (field_name, field) in &FLAGS[..if invalid { 2 } else { 1 }] {
                        let mut select = entries(false)
                            .small(small)
                            .disabled(disabled)
                            .invalid(invalid);
                        if chosen {
                            select = select.selected(1);
                        }
                        let built = specimen(
                            vec![
                                ("data-trigger-size", size.into()),
                                ("data-trigger-value", value.into()),
                                ("data-trigger-disabled", disabled_name.into()),
                                ("data-trigger-invalid", invalid_name.into()),
                                ("data-trigger-field", (*field_name).into()),
                            ],
                            select,
                        );
                        list.push((built, *field));
                    }
                }
            }
        }
    }
    list
}

fn lists() -> Vec<Specimen> {
    let mut list = Vec::new();
    for (name, long) in [("groups", false), ("long", true)] {
        for (align_name, align) in FLAGS {
            let select = entries(long)
                .selected(if long { 20 } else { 1 })
                .align_item_with_trigger(align)
                .class("w-48");
            list.push(specimen(
                vec![
                    ("data-list", name.into()),
                    ("data-list-align", align_name.into()),
                ],
                select,
            ));
        }
    }
    // Our list has no side to ask for: it opens below, or above where the
    // check puts the trigger near the lower edge. It never opens beside.
    for side in ["bottom", "top"] {
        for (align_name, align) in FLAGS {
            let select = entries(false)
                .selected(1)
                .align_item_with_trigger(align)
                .class("w-48");
            list.push(specimen(
                vec![
                    ("data-side-wanted", side.into()),
                    ("data-side-align", align_name.into()),
                ],
                select,
            ));
        }
    }
    list
}

#[cfg(target_arch = "wasm32")]
fn query(name: &str) -> Option<String> {
    let search = web_sys::window()?.location().search().ok()?;
    search.trim_start_matches('?').split('&').find_map(|pair| {
        let (key, value) = pair.split_once('=')?;
        (key == name).then(|| value.to_owned())
    })
}

#[cfg(not(target_arch = "wasm32"))]
fn query(_: &str) -> Option<String> {
    None
}

/// The Select whose position is compared, or the list of the specimens that
/// `specimen` names.
fn placed() -> Specimen {
    if let Some(wanted) = query("specimen") {
        let found = lists().into_iter().find(|(data, _)| {
            let values: Vec<_> = data.iter().map(|(_, value)| value.as_str()).collect();
            values.join("-") == wanted
        });
        if let Some(found) = found {
            return found;
        }
    }
    let long = query("list").as_deref() == Some("long");
    let mut select = entries(long)
        .align_item_with_trigger(query("align").as_deref() == Some("true"))
        .class("w-48");
    let count = if long {
        LONG
    } else {
        FRUITS.len() + VEGETABLES.len()
    };
    match query("chosen").as_deref() {
        Some("first") => select = select.selected(0),
        Some("middle") => select = select.selected(count / 2),
        Some("last") => select = select.selected(count - 1),
        _ => {}
    }
    let list = if long { "long" } else { "groups" };
    specimen(vec![("data-placed-list", list.into())], select)
}

fn page(content: View) -> View {
    let right_to_left = query("lang").is_some_and(|lang| lang != "en");
    let direction = if right_to_left {
        mikui_core::layout::Direction::Rtl
    } else {
        mikui_core::layout::Direction::Ltr
    };
    View::new().class("p-6").child(content.direction(direction))
}

pub(super) fn examples() -> View {
    let mut column = View::new().class("flex flex-col gap-12 p-12");
    for ((_, select), in_field) in triggers() {
        let row = View::new().class("flex h-10");
        column = column.child(if in_field {
            // As wide as its trigger, as the reference's wrapper is.
            row.child(View::new().child(Field::new("", select).invalid(true)))
        } else {
            row.child(select)
        });
    }
    // With room above and below, so that no side is flipped.
    for (_, select) in lists() {
        column = column.child(View::new().class("h-96"));
        column = column.child(View::new().class("flex").child(select));
    }
    page(column.child(View::new().class("h-96")))
}

pub(super) fn placed_example() -> View {
    // The canvas cannot move a node, so it takes the trigger's corner here, in
    // steps of the spacing scale.
    let step = |name| {
        query(name)
            .and_then(|at| at.parse::<u32>().ok())
            .map(|at| at / 4)
    };
    match (step("x"), step("y")) {
        (Some(x), Some(y)) => {
            let right_to_left = query("lang").is_some_and(|lang| lang != "en");
            let direction = if right_to_left {
                mikui_core::layout::Direction::Rtl
            } else {
                mikui_core::layout::Direction::Ltr
            };
            let select = View::new().class("flex").child(placed().1);
            View::new().class(format!("pt-{y}")).child(
                View::new()
                    .class("flex")
                    .child(View::new().class(format!("w-{x} h-8")))
                    .child(select.direction(direction)),
            )
        }
        _ => page(View::new().child(View::new().class("flex").child(placed().1))),
    }
}

/// Names each specimen's wrapper, list and items as the reference does, in the
/// DOM pane.
#[cfg(all(target_arch = "wasm32", not(feature = "webgpu-canvas")))]
pub(super) fn mount(placed_only: bool) -> Result<(), wasm_bindgen::JsValue> {
    use wasm_bindgen::{JsCast, JsValue};
    let Some(document) = web_sys::window().and_then(|window| window.document()) else {
        return Ok(());
    };
    let specimens = if placed_only {
        vec![placed()]
    } else {
        triggers()
            .into_iter()
            .map(|(specimen, _)| specimen)
            .chain(lists())
            .collect()
    };
    for (data, _) in specimens {
        let name = data
            .iter()
            .map(|(_, value)| value.as_str())
            .collect::<Vec<_>>()
            .join("-");
        let root = document
            .get_element_by_id(&name)
            .and_then(|trigger| trigger.parent_element())
            .ok_or_else(|| JsValue::from_str(&name))?;
        let wrapper = root
            .parent_element()
            .ok_or_else(|| JsValue::from_str(&name))?;
        let panel = root
            .query_selector("[data-slot=select-content]")?
            .ok_or_else(|| JsValue::from_str(&name))?;
        for element in [&wrapper, &panel] {
            for (key, value) in &data {
                element.set_attribute(key, value)?;
            }
        }
        if placed_only {
            wrapper.set_attribute("data-placed", "")?;
            wrapper
                .unchecked_ref::<web_sys::HtmlElement>()
                .style()
                .set_property("position", "fixed")?;
        }
        for (selector, attribute, value) in [
            ("[role=group]", "data-group", "first"),
            ("[data-slot=select-label]", "data-heading", "first"),
            ("[role=option][aria-label=Apple]", "data-item", "other"),
            ("[role=option][aria-label=Banana]", "data-item", "chosen"),
            ("[role=option][aria-label=Grapes]", "data-item", "disabled"),
        ] {
            if let Some(element) = panel.query_selector(selector)? {
                element.set_attribute(attribute, value)?;
            }
        }
    }
    Ok(())
}
