#![cfg(target_arch = "wasm32")]
//! Browser regression tests for `Table`/`TableCell` (#274; review round 2).
//!
//! Runs against the DOM, so it needs a real browser:
//! `wasm-pack test --headless --chrome crates/web` (or `--firefox`).

use mikui_core::components::{Mikui as CoreMikui, Table, TableCell, TableRow};
use mikui_web::render::{render_tree, WebRendererRegistry};
use mikui_web::utils::document;
use std::cell::RefCell;
use std::rc::Rc;
use wasm_bindgen::JsCast;
use wasm_bindgen_test::*;

wasm_bindgen_test_configure!(run_in_browser);

fn render(core: CoreMikui) -> web_sys::Element {
    let (tree, _unused_registry) = core.into_parts();
    let tree_rc = Rc::new(RefCell::new(tree));
    let doc = document();
    let registry = WebRendererRegistry::with_defaults();
    let wrapper = {
        let tree_ref = tree_rc.borrow();
        render_tree(&tree_ref, &doc, &registry, "", &tree_rc).expect("render_tree")
    };
    doc.body()
        .expect("document body")
        .append_child(&wrapper)
        .expect("append wrapper");
    wrapper
}

/// A column header (`<th scope="col">`) is distinct from a row header
/// (`<th scope="row">`) — review round 2 found every header always got
/// `scope="col"` and `role="columnheader"`, even when constructed via
/// `TableCell::row_header`/`row_header_text`, which this module's own doc
/// comment always claimed was supported. A plain data cell (`<td>`) gets
/// no `scope` attribute at all.
#[wasm_bindgen_test]
fn column_header_row_header_and_data_cells_get_distinct_tags_scopes_and_roles() {
    let core = CoreMikui::new().child(
        Table::new()
            .header(TableRow::new().cell(TableCell::header_text("Name")))
            .footer_row(
                TableRow::new()
                    .cell(TableCell::row_header_text("Total"))
                    .cell(TableCell::text("3 members")),
            ),
    );
    let wrapper = render(core);

    let column_header = wrapper
        .query_selector("thead th")
        .expect("query_selector")
        .expect("a column-header th")
        .dyn_into::<web_sys::HtmlElement>()
        .expect("th is an HtmlElement");
    assert_eq!(column_header.get_attribute("scope"), Some("col".into()));
    assert_eq!(
        column_header.get_attribute("role"),
        Some("columnheader".into())
    );

    let row_header = wrapper
        .query_selector("tfoot th")
        .expect("query_selector")
        .expect("a row-header th")
        .dyn_into::<web_sys::HtmlElement>()
        .expect("th is an HtmlElement");
    assert_eq!(row_header.get_attribute("scope"), Some("row".into()));
    assert_eq!(row_header.get_attribute("role"), Some("rowheader".into()));

    let data_cell = wrapper
        .query_selector("tfoot td")
        .expect("query_selector")
        .expect("a data td")
        .dyn_into::<web_sys::HtmlElement>()
        .expect("td is an HtmlElement");
    assert_eq!(data_cell.get_attribute("scope"), None);
    assert_eq!(data_cell.get_attribute("role"), Some("cell".into()));
}

/// Cross-row column alignment on `mikui-web` (review round 2's explicit
/// ask): unlike `mikui-wgpu`/`mikui-console`, `mikui-web` renders a real
/// `<table>`/`<thead>`/`<tbody>`/`<tr>`/`<th>`/`<td>` tree and does no
/// pixel-position computation of its own — the browser's own native table
/// layout algorithm sizes every column from the widest cell *in that
/// column across every row*, for free, with no width class needed at all.
/// A much shorter header cell ("Name") and a much longer body cell
/// ("Alexandria Hopkins") in the same column must still end up left-
/// aligned, because the browser, not `mikui-web`, owns that computation.
#[wasm_bindgen_test]
fn table_columns_stay_aligned_across_rows_via_the_browsers_native_table_layout() {
    let core = CoreMikui::new().child(
        Table::new()
            .header(
                TableRow::new()
                    .cell(TableCell::header_text("Name"))
                    .cell(TableCell::header_text("Status")),
            )
            .row(
                TableRow::new()
                    .cell(TableCell::text("Al"))
                    .cell(TableCell::text("Active")),
            )
            .row(
                TableRow::new()
                    .cell(TableCell::text("Alexandria Hopkins"))
                    .cell(TableCell::text("Invited")),
            ),
    );
    let wrapper = render(core);
    assert!(
        wrapper
            .query_selector("table")
            .expect("query_selector")
            .is_some(),
        "Table must render a real <table>"
    );

    // No `query_selector_all` (not in this crate's `web-sys` feature list,
    // and adding it just for one test isn't worth the extra generated
    // bindings) — each row is reached by its own specific selector
    // instead, which the fixture's fixed 1-header/2-body shape allows.
    let row_selectors = ["thead tr", "tbody tr:nth-child(1)", "tbody tr:nth-child(2)"];
    let mut lefts: Vec<(f64, f64)> = Vec::new();
    for selector in row_selectors {
        let row = wrapper
            .query_selector(selector)
            .expect("query_selector")
            .unwrap_or_else(|| panic!("no row matching {selector:?}"));
        let first = row
            .query_selector("th, td")
            .expect("query_selector")
            .expect("first cell")
            .dyn_into::<web_sys::HtmlElement>()
            .unwrap();
        let second = row
            .query_selector("th:nth-of-type(2), td:nth-of-type(2)")
            .expect("query_selector")
            .expect("second cell")
            .dyn_into::<web_sys::HtmlElement>()
            .unwrap();
        lefts.push((
            first.get_bounding_client_rect().left(),
            second.get_bounding_client_rect().left(),
        ));
    }
    let (name_col, status_col) = lefts[0];
    for (row_name_col, row_status_col) in &lefts[1..] {
        assert!(
            (row_name_col - name_col).abs() < 0.5,
            "every row's first column must align with the header's: {lefts:?}"
        );
        assert!(
            (row_status_col - status_col).abs() < 0.5,
            "every row's second column must align with the header's: {lefts:?}"
        );
    }
    assert!(
        status_col > name_col,
        "the Status column must sit to the right of the Name column"
    );
}
