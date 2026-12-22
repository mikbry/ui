use std::{cell::Cell, rc::Rc};

use mikui_core::components::{Select, SelectOption, View};

use super::{viewer_rows::Rows, viewer_rtl::localized_with_query};

const STATUS_VALUES: [&str; 5] = ["", "todo", "in-progress", "done", "cancelled"];
const STATUS_PARAM: &str = "native-select-status";

fn statuses(labels: [&str; 5]) -> Select {
    STATUS_VALUES
        .into_iter()
        .zip(labels)
        .fold(Select::native(labels[0]), |select, (value, label)| {
            select.item(SelectOption::new(value, label))
        })
}

fn demo() -> Select {
    statuses(["Select status", "Todo", "In Progress", "Done", "Cancelled"])
}

fn groups() -> Select {
    Select::native("Select department")
        .item(SelectOption::new("", "Select department"))
        .group(
            "Engineering",
            [
                SelectOption::new("frontend", "Frontend"),
                SelectOption::new("backend", "Backend"),
                SelectOption::new("devops", "DevOps"),
            ],
        )
        .group(
            "Sales",
            [
                SelectOption::new("sales-rep", "Sales Rep"),
                SelectOption::new("account-manager", "Account Manager"),
                SelectOption::new("sales-director", "Sales Director"),
            ],
        )
        .group(
            "Operations",
            [
                SelectOption::new("support", "Customer Support"),
                SelectOption::new("product-manager", "Product Manager"),
                SelectOption::new("ops-manager", "Operations Manager"),
            ],
        )
}

fn fruits(label: &str) -> Select {
    Select::native(label)
        .item(SelectOption::new("", label))
        .item(SelectOption::new("apple", "Apple"))
        .item(SelectOption::new("banana", "Banana"))
        .item(SelectOption::new("blueberry", "Blueberry"))
}

fn disabled() -> Select {
    fruits("Disabled").disabled(true)
}

fn invalid() -> Select {
    fruits("Error state").invalid(true)
}

fn status_index(query: &str) -> usize {
    query
        .trim_start_matches('?')
        .split('&')
        .find_map(|pair| {
            let (key, value) = pair.split_once('=')?;
            (key == STATUS_PARAM).then_some(value)
        })
        .and_then(|value| STATUS_VALUES.iter().position(|&status| status == value))
        .unwrap_or_default()
}

fn query_with_status(query: &str, index: usize) -> String {
    let mut params: Vec<_> = query
        .trim_start_matches('?')
        .split('&')
        .filter(|pair| !pair.is_empty() && pair.split('=').next() != Some(STATUS_PARAM))
        .map(str::to_owned)
        .collect();
    if let Some(value) = STATUS_VALUES.get(index).filter(|value| !value.is_empty()) {
        params.push(format!("{STATUS_PARAM}={value}"));
    }
    format!("?{}", params.join("&"))
}

fn rtl() -> View {
    #[cfg(target_arch = "wasm32")]
    let query = web_sys::window()
        .and_then(|window| window.location().search().ok())
        .unwrap_or_default();
    #[cfg(not(target_arch = "wasm32"))]
    let query = String::new();

    let selected = Rc::new(Cell::new(status_index(&query)));
    let commit = Rc::clone(&selected);
    localized_with_query(
        |language| {
            let select = match language {
                "en" => demo(),
                "he" => statuses(["בחר סטטוס", "לעשות", "בתהליך", "הושלם", "בוטל"]),
                _ => statuses(["اختر الحالة", "مهام", "قيد التنفيذ", "منجز", "ملغي"]),
            };
            select
                .selected(commit.get())
                .on_change(move |index| commit.set(index))
        },
        move |query| query_with_status(query, selected.get()),
    )
}

pub(super) fn examples() -> View {
    Rows::new(include_str!("../viewer-native-select-rows.json"))
        .sample("demo", demo())
        .sample("groups", groups())
        .sample("disabled", disabled())
        .sample("invalid", invalid())
        .sample("rtl", rtl())
        .finish()
}

#[cfg(test)]
mod tests {
    use super::{query_with_status, status_index};
    use mikui_core::components::{select, Mikui};
    use mikui_runtime::NodeKind;

    #[test]
    fn examples_mount_native_selects_with_real_empty_options() {
        let app = Mikui::new().child(super::examples());
        let controls = app
            .tree()
            .nodes()
            .filter_map(|node| match &node.kind {
                NodeKind::Custom { type_name, props }
                    if type_name == "select" && props["option_meta"][0]["value"] == "" =>
                {
                    Some((node.id, props))
                }
                _ => None,
            })
            .collect::<Vec<_>>();
        assert_eq!(controls.len(), 5);
        for (_, props) in &controls {
            assert_eq!(props["selected"], 0);
            assert_eq!(props["option_meta"][0]["disabled"], false);
        }
        assert!(controls.iter().any(|(_, props)| props["disabled"] == true));
        assert!(controls
            .iter()
            .any(|(id, _)| select::is_invalid(app.tree(), *id)));
        assert!(controls
            .iter()
            .any(|(_, props)| props["option_meta"][1]["group"] == "Engineering"));
    }

    #[test]
    fn locale_navigation_carries_known_values_and_keeps_other_query_parameters() {
        let query =
            "?component=native-select&theme=dark&lang=he&variant=a%20b&native-select-status=done";
        assert_eq!(status_index(query), 3);
        let next = query_with_status(query, 2);
        assert_eq!(next, "?component=native-select&theme=dark&lang=he&variant=a%20b&native-select-status=in-progress");
        assert_eq!(status_index(&next), 2);
        let cleared = query_with_status(&next, 0);
        assert_eq!(status_index(&cleared), 0);
        assert!(!cleared.contains("native-select-status"));
        assert_eq!(status_index("?native-select-status=unexpected"), 0);
    }
}
