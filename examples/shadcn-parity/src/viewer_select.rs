//! The seven Select examples. Both hosts use the public `Select` with option
//! values and groups.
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

/// The empty choice followed by `items`.
fn choices(label: &str, placeholder: &str, items: &[(&str, &str)]) -> Select {
    options(items).into_iter().fold(
        Select::native(label).item(SelectOption::new("", placeholder)),
        Select::item,
    )
}

/// Upstream has `w-full max-w-48`. The DOM `Select` does not follow those two, so
/// the example gives it a width.
fn demo() -> Select {
    Select::native("Fruit")
        .item(SelectOption::new("", "Select a fruit"))
        .group("Fruits", options(&FRUITS))
        .class("w-48")
}

/// The second `Field` gives the Select its width. Its empty label leaves a gap.
fn align_item() -> FieldGroup {
    FieldGroup::new()
        .width(FieldWidth::Xs)
        .child(
            Field::new("Align Item", Switch::new().id("align-item").checked(true))
                .description("Toggle to align the item with the trigger.")
                .orientation(FieldOrientation::Horizontal),
        )
        .child(Field::new(
            "",
            choices("Fruit", "Select a fruit", &FRUITS).selected(2),
        ))
}

fn groups() -> Select {
    Select::native("Produce")
        .placeholder("Select a fruit")
        .group("Fruits", options(&FRUITS[..3]))
        .group(
            "Vegetables",
            options(&[
                ("carrot", "Carrot"),
                ("broccoli", "Broccoli"),
                ("spinach", "Spinach"),
            ]),
        )
        .class("w-48")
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
            Select::native("Timezone").placeholder("Select a timezone"),
            |select, (region, zones)| select.group(region, options(zones)),
        )
        .class("w-64")
}

fn disabled() -> Select {
    let items = FRUITS
        .into_iter()
        .map(|(value, label)| SelectOption::new(value, label).disabled(value == "grapes"));
    items
        .fold(
            Select::native("Fruit").item(SelectOption::new("", "Select a fruit")),
            Select::item,
        )
        .disabled(true)
        .class("w-48")
}

fn invalid() -> View {
    let select = choices("Fruit", "Select a fruit", &FRUITS[..3]).invalid(true);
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
            let select = Select::native(text[0])
                .placeholder(text[0])
                .group(text[1], produce(1, 6))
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
