//! The seven Select examples, composed as the reference composes them.
use std::{cell::Cell, rc::Rc};

use mikui_core::components::{
    Field, FieldGroup, FieldOrientation, FieldWidth, Select, SelectOption, Switch, View,
};

use super::{viewer_rows::Rows, viewer_rtl::localized_with_query};

const FRUITS: [(&str, &str); 5] = [
    ("apple", "Apple"),
    ("banana", "Banana"),
    ("blueberry", "Blueberry"),
    ("grapes", "Grapes"),
    ("pineapple", "Pineapple"),
];

fn options(items: &[(&str, &str)]) -> Vec<SelectOption> {
    items
        .iter()
        .map(|&(value, label)| SelectOption::new(value, label))
        .collect()
}

/// The listed item without a value, then `items`, in one group without a
/// heading, as the reference has them.
fn choices(label: &str, placeholder: &str, items: Vec<SelectOption>) -> Select {
    Select::new().aria_label(label).group(
        "",
        std::iter::once(SelectOption::without_value(placeholder)).chain(items),
    )
}

fn demo() -> Select {
    let items = std::iter::once(SelectOption::without_value("Select a fruit"));
    Select::new()
        .aria_label("Fruit")
        .group("Fruits", items.chain(options(&FRUITS)))
        .class("w-full max-w-48")
}

/// The id by which the host finds the Select that the Switch changes.
const ALIGN_SELECT: &str = "align-item-select";

/// The second `Field` gives the Select its width.
fn align_item() -> FieldGroup {
    FieldGroup::new()
        .width(FieldWidth::Xs)
        .child(
            Field::new(
                "Align Item",
                Switch::new()
                    .id("align-item")
                    .checked(true)
                    .on_change(set_align_item),
            )
            .description("Toggle to align the item with the trigger.")
            .orientation(FieldOrientation::Horizontal),
        )
        .child(Field::new(
            "",
            choices("Fruit", "Select a fruit", options(&FRUITS))
                .id(ALIGN_SELECT)
                .selected(2),
        ))
}

#[cfg(not(target_arch = "wasm32"))]
fn set_align_item(_: bool) {}

/// The page runs no view again, so the host changes the mounted Select, after
/// the Switch's handler has returned.
#[cfg(target_arch = "wasm32")]
fn set_align_item(align: bool) {
    use wasm_bindgen::{closure::Closure, JsCast};
    let apply = Closure::once_into_js(move || host::set_align_item(align));
    if let Some(window) = web_sys::window() {
        let _ = window.set_timeout_with_callback(apply.unchecked_ref());
    }
}

/// The Select of the `align-item` example in a mounted tree.
#[cfg(target_arch = "wasm32")]
fn align_select(tree: &mikui_runtime::AppTree) -> Option<mikui_runtime::NodeId> {
    tree.nodes()
        .find(|node| {
            matches!(&node.kind, mikui_runtime::NodeKind::Custom { type_name, props }
                if type_name == "select" && props["id"] == ALIGN_SELECT)
        })
        .map(|node| node.id)
}

#[cfg(all(target_arch = "wasm32", not(feature = "webgpu-canvas")))]
pub(super) mod host {
    use std::cell::RefCell;

    thread_local! {
        static MOUNT: RefCell<Option<mikui_web::DomMount>> = const { RefCell::new(None) };
    }

    /// Keeps the page's mount for the Switch.
    pub(crate) fn keep(mount: mikui_web::DomMount) {
        MOUNT.set(Some(mount));
    }

    pub(super) fn set_align_item(align: bool) {
        MOUNT.with_borrow(|mount| {
            let Some(mount) = mount else { return };
            let id = super::align_select(&mount.tree());
            if let Some(Err(error)) = id.map(|id| mount.set_select_align_item(id, align)) {
                web_sys::console::error_1(&error.to_string().into());
            }
        });
    }
}

#[cfg(all(target_arch = "wasm32", feature = "webgpu-canvas"))]
mod host {
    pub(super) fn set_align_item(align: bool) {
        crate::canvas_demo::with_canvas(|canvas| {
            let mut id = None;
            canvas.inspect(|tree, _| id = super::align_select(tree));
            if let Some(Err(error)) = id.map(|id| canvas.set_select_align_item(id, align)) {
                web_sys::console::error_1(&error.to_string().into());
            }
        });
    }
}

fn groups() -> Select {
    Select::new()
        .aria_label("Produce")
        .placeholder("Select a fruit")
        .group("Fruits", options(&FRUITS[..3]))
        .separator()
        .group(
            "Vegetables",
            options(&[
                ("carrot", "Carrot"),
                ("broccoli", "Broccoli"),
                ("spinach", "Spinach"),
            ]),
        )
        .class("w-full max-w-48")
}

const ZONES: [(&str, &[(&str, &str)]); 5] = [
    (
        "North America",
        &[
            ("est", "Eastern Standard Time"),
            ("cst", "Central Standard Time"),
            ("mst", "Mountain Standard Time"),
            ("pst", "Pacific Standard Time"),
            ("akst", "Alaska Standard Time"),
            ("hst", "Hawaii Standard Time"),
        ],
    ),
    (
        "Europe & Africa",
        &[
            ("gmt", "Greenwich Mean Time"),
            ("cet", "Central European Time"),
            ("eet", "Eastern European Time"),
            ("west", "Western European Summer Time"),
            ("cat", "Central Africa Time"),
            ("eat", "East Africa Time"),
        ],
    ),
    (
        "Asia",
        &[
            ("msk", "Moscow Time"),
            ("ist", "India Standard Time"),
            ("cst_china", "China Standard Time"),
            ("jst", "Japan Standard Time"),
            ("kst", "Korea Standard Time"),
            ("ist_indonesia", "Indonesia Central Standard Time"),
        ],
    ),
    (
        "Australia & Pacific",
        &[
            ("awst", "Australian Western Standard Time"),
            ("acst", "Australian Central Standard Time"),
            ("aest", "Australian Eastern Standard Time"),
            ("nzst", "New Zealand Standard Time"),
            ("fjt", "Fiji Time"),
        ],
    ),
    (
        "South America",
        &[
            ("art", "Argentina Time"),
            ("bot", "Bolivia Time"),
            ("brt", "Brasilia Time"),
            ("clt", "Chile Standard Time"),
        ],
    ),
];

fn scrollable() -> Select {
    ZONES
        .into_iter()
        .fold(
            Select::new()
                .aria_label("Timezone")
                .placeholder("Select a timezone"),
            |select, (region, zones)| select.group(region, options(zones)),
        )
        .class("w-full max-w-64")
}

fn disabled() -> Select {
    let items = FRUITS
        .into_iter()
        .map(|(value, label)| SelectOption::new(value, label).disabled(value == "grapes"));
    choices("Fruit", "Select a fruit", items.collect())
        .disabled(true)
        .class("w-full max-w-48")
}

/// The `Field`'s label names the Select.
fn invalid() -> View {
    let select = choices("Fruit", "Select a fruit", options(&FRUITS[..3])).invalid(true);
    let field = Field::new("Fruit", select).errors(["Please select a fruit."]);
    View::new().class("w-full max-w-48").child(field)
}

const SELECTION_PARAM: &str = "select-fruit";
const VALUES: [&str; 9] = [
    "",
    "apple",
    "banana",
    "blueberry",
    "grapes",
    "pineapple",
    "carrot",
    "broccoli",
    "spinach",
];

/// Placeholder, the two headings, five fruits and three vegetables.
fn translations(language: &str) -> [&'static str; 11] {
    match language {
        "en" => [
            "Select a fruit",
            "Fruits",
            "Vegetables",
            "Apple",
            "Banana",
            "Blueberry",
            "Grapes",
            "Pineapple",
            "Carrot",
            "Broccoli",
            "Spinach",
        ],
        "he" => [
            "בחר פרי",
            "פירות",
            "ירקות",
            "תפוח",
            "בננה",
            "אוכמניה",
            "ענבים",
            "אננס",
            "גזר",
            "ברוקולי",
            "תרד",
        ],
        _ => [
            "اختر فاكهة",
            "الفواكه",
            "الخضروات",
            "تفاح",
            "موز",
            "توت أزرق",
            "عنب",
            "أناناس",
            "جزر",
            "بروكلي",
            "سبانخ",
        ],
    }
}

fn saved_value(query: &str) -> &'static str {
    query
        .trim_start_matches('?')
        .split('&')
        .find_map(|pair| {
            let (key, value) = pair.split_once('=')?;
            (key == SELECTION_PARAM).then_some(value)
        })
        .and_then(|value| VALUES.into_iter().find(|&option| option == value))
        .unwrap_or_default()
}

fn query_with_value(query: &str, value: &str) -> String {
    let mut params: Vec<_> = query
        .trim_start_matches('?')
        .split('&')
        .filter(|pair| !pair.is_empty() && pair.split('=').next() != Some(SELECTION_PARAM))
        .collect();
    let selection = format!("{SELECTION_PARAM}={value}");
    params.push(&selection);
    format!("?{}", params.join("&"))
}

fn rtl() -> View {
    #[cfg(target_arch = "wasm32")]
    let query = web_sys::window()
        .and_then(|window| window.location().search().ok())
        .unwrap_or_default();
    #[cfg(not(target_arch = "wasm32"))]
    let query = String::new();
    let selected = Rc::new(Cell::new(saved_value(&query)));
    let change = Rc::clone(&selected);
    localized_with_query(
        move |language| {
            let text = translations(language);
            let produce = |from: usize, to: usize| {
                (from..to).map(move |i| SelectOption::new(VALUES[i], text[i + 2]))
            };
            // The placeholder is not an option, so indices start at Apple.
            let index = VALUES[1..].iter().position(|&value| value == change.get());
            let select = Select::new()
                .aria_label(text[0])
                .placeholder(text[0])
                .group(text[1], produce(1, 6))
                .separator()
                .group(text[2], produce(6, 9));
            let select = match index {
                Some(index) => select.selected(index),
                None => select,
            };
            select
                .on_value_change(move |value| {
                    if let Some(option) = VALUES.into_iter().find(|&option| option == value) {
                        change.set(option);
                    }
                })
                .class("w-32")
        },
        move |query| query_with_value(query, selected.get()),
    )
}

pub(super) fn examples() -> View {
    Rows::new(include_str!("../viewer-select-rows.json"))
        .sample("demo", demo())
        .sample("align-item", align_item())
        .sample("groups", groups())
        .sample("scrollable", scrollable())
        .sample("disabled", disabled())
        .sample("invalid", invalid())
        .sample("rtl", rtl())
        .finish()
}

#[cfg(test)]
mod tests {
    use super::*;
    use mikui_core::components::{select::selected_value, Mikui};
    use mikui_runtime::NodeKind;

    #[test]
    fn seven_selects_start_on_the_pinned_values() {
        let app = Mikui::new().child(examples());
        let values: Vec<_> = app
            .tree()
            .nodes()
            .filter_map(|node| match &node.kind {
                NodeKind::Custom { type_name, props }
                    if type_name == "select" && props["id"] != "language-selector" =>
                {
                    Some(selected_value(props).unwrap_or_default().to_owned())
                }
                _ => None,
            })
            .collect();
        assert_eq!(values, ["", "banana", "", "", "", "", ""]);
        let query = query_with_value("?lang=he&select-fruit=apple", "carrot");
        assert_eq!(query, "?lang=he&select-fruit=carrot");
        assert_eq!(saved_value(&query), "carrot");
        assert_eq!(saved_value("?select-fruit=bogus"), "");
    }
}
