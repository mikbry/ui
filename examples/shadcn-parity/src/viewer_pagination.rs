//! The pinned examples use native destinations, including on the current page.
use super::{viewer_rows::Rows, viewer_rtl::localized_with_query};
use mikui_core::components::{PaginationLinks, Select, SelectOption, View};
use std::{cell::Cell, rc::Rc};

fn navigation(previous: &str, pages: [&str; 3], next: &str) -> PaginationLinks {
    PaginationLinks::new()
        .previous("#", previous)
        .page(pages[0], "#", false)
        .page(pages[1], "#", true)
        .page(pages[2], "#", false)
        .ellipsis()
        .next("#", next)
}

fn demo() -> PaginationLinks {
    navigation("Previous", ["1", "2", "3"], "Next")
}

fn simple() -> PaginationLinks {
    (1..=5).fold(PaginationLinks::new(), |links, page| {
        links.page(page.to_string(), "#", page == 2)
    })
}

const SIZES: [&str; 4] = ["10", "25", "50", "100"];
const DEFAULT_SIZE: usize = 1;

fn icons_only(selected: &Rc<Cell<usize>>) -> View {
    let label = "Rows per page";
    let size = Rc::clone(selected);
    let select = SIZES.into_iter().fold(
        Select::native(label)
            .id("select-rows-per-page")
            .selected(size.get())
            .on_change(move |index| size.set(index)),
        |control, value| control.item(SelectOption::new(value, value)),
    );
    PaginationLinks::new()
        .previous("#", "Previous")
        .next("#", "Next")
        .with_page_size(label, select)
}

// The viewer reloads the pane when the language changes. Carry the committed
// page size with it, using only values offered by the real field.
fn page_size_index(query: &str) -> usize {
    query
        .trim_start_matches('?')
        .split('&')
        .find_map(|pair| pair.strip_prefix("page-size="))
        .and_then(|value| SIZES.iter().position(|size| *size == value))
        .unwrap_or(DEFAULT_SIZE)
}

fn query_with_size(query: &str, index: usize) -> String {
    let mut params: Vec<_> = query
        .trim_start_matches('?')
        .split('&')
        .filter(|pair| !pair.is_empty() && pair.split('=').next() != Some("page-size"))
        .map(str::to_owned)
        .collect();
    if let Some(value) = SIZES.get(index).filter(|_| index != DEFAULT_SIZE) {
        params.push(format!("page-size={value}"));
    }
    format!("?{}", params.join("&"))
}

fn rtl(selected: Rc<Cell<usize>>) -> View {
    localized_with_query(
        |language| match language {
            "en" => demo(),
            "he" => navigation("הקודם", ["1", "2", "3"], "הבא"),
            _ => navigation("السابق", ["١", "٢", "٣"], "التالي"),
        },
        move |query| query_with_size(query, selected.get()),
    )
}

pub(super) fn examples() -> View {
    #[cfg(target_arch = "wasm32")]
    let query = web_sys::window()
        .and_then(|window| window.location().search().ok())
        .unwrap_or_default();
    #[cfg(not(target_arch = "wasm32"))]
    let query = String::new();
    let selected = Rc::new(Cell::new(page_size_index(&query)));
    Rows::new(include_str!("../viewer-pagination-rows.json"))
        .sample("demo", demo())
        .sample("simple", simple())
        .sample("icons-only", icons_only(&selected))
        .sample("rtl", rtl(selected))
        .finish()
}

#[cfg(test)]
mod tests {
    use mikui_core::{
        components::{select, Mikui},
        headless::link::Link,
    };
    use mikui_runtime::{view_geometry::ElementAttributes, NodeKind};

    #[test]
    fn four_rows_keep_current_links_and_the_real_page_size_field() {
        let app = Mikui::new().child(super::examples());
        let tree = app.tree();
        let links = tree
            .nodes()
            .filter_map(|node| {
                let link = tree.binding::<Link>(node.id)?;
                let attrs = tree.presentation::<ElementAttributes>(node.id)?;
                Some((link, attrs))
            })
            .collect::<Vec<_>>();
        assert_eq!(links.len(), 17);
        assert!(links.iter().all(|(link, _)| link.href == "#"));
        let current = links
            .iter()
            .filter(|(_, attrs)| {
                attrs
                    .0
                    .iter()
                    .any(|(key, value)| *key == "aria-current" && value == "page")
            })
            .map(|(link, _)| link.name.as_str())
            .collect::<Vec<_>>();
        assert_eq!(current, ["2", "2", "٢"]);
        let field = tree
            .nodes()
            .find_map(|node| match &node.kind {
                NodeKind::Custom { type_name, props }
                    if type_name == "select" && props["id"] == "select-rows-per-page" =>
                {
                    Some(props)
                }
                _ => None,
            })
            .unwrap();
        assert_eq!(select::selected_value(field), Some("25"));
        assert_eq!(field["options"].as_array().unwrap().len(), 4);
    }

    #[test]
    fn language_changes_preserve_only_supported_page_sizes() {
        let query = "?lang=he&page-size=50&theme=dark";
        assert_eq!(super::page_size_index(query), 2);
        let updated = super::query_with_size(query, 3);
        assert_eq!(updated, "?lang=he&theme=dark&page-size=100");
        assert_eq!(super::query_with_size(&updated, 1), "?lang=he&theme=dark");
        assert_eq!(super::page_size_index("?page-size=0"), super::DEFAULT_SIZE);
    }
}
