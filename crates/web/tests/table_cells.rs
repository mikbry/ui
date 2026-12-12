#![cfg(target_arch = "wasm32")]
//! Browser regression tests for `Table`/`TableCell` (#274; review round 2).
//!
//! Runs against the DOM, so it needs a real browser:
//! `wasm-pack test --headless --chrome crates/web` (or `--firefox`).

use mikui_core::components::{Mikui as CoreMikui, Table, TableCell, TableRow};
use mikui_web::measure::table_column_pixel_widths;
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
/// `<table>`/`<thead>`/`<tbody>`/`<tr>`/`<th>`/`<td>` tree. As of #274
/// review round 8, column widths are no longer left entirely to the
/// browser's own native table-layout algorithm — `render.rs`'s
/// `NodeKind::Table` arm emits an explicit `<colgroup>` of F1-negotiated
/// pixel widths and sets `table-layout: fixed`, the same shared layout
/// engine `mikui-wgpu`/`mikui-console` both route through (see
/// `table_column_pixel_widths_matches_the_rendered_colgroup` below for
/// the value-level check) — but the *alignment* guarantee this test
/// checks is unchanged either way: a much shorter header cell ("Name")
/// and a much longer body cell ("Alexandria Hopkins") in the same column
/// must still end up left-aligned, because every row shares the exact
/// same `<colgroup>`.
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

/// #274 review round 8: the DOM's own `<colgroup>` must carry exactly
/// the widths `table_column_pixel_widths` (the pure function `render.
/// rs`'s `NodeKind::Table` arm calls) computes for the same tree and
/// viewport — not just "some" width, and not the browser's own
/// independently-negotiated one. This is the DOM-side half of the
/// cross-backend equality the issue's acceptance criterion asks for;
/// `mikui-layout`'s own `table_column_widths_agrees_with_compute_
/// layouts_own_cell_rects` test and `mikui-console`'s `console_table_
/// column_widths_agree_with_compute_layouts_own_cell_widths` test are
/// the other two legs, all three checked against the same `compute_
/// layout` reference per-backend.
#[wasm_bindgen_test]
fn table_column_pixel_widths_matches_the_rendered_colgroup() {
    let core = CoreMikui::new().child(
        Table::new().row(
            TableRow::new()
                .cell(TableCell::text("a long first column of text"))
                .cell(TableCell::text("a long second column of text")),
        ),
    );
    let (tree, _unused_registry) = core.into_parts();
    let table_id = tree.get(tree.root()).expect("root must exist").children[0];

    let viewport_width = web_sys::window()
        .expect("window")
        .inner_width()
        .expect("inner_width")
        .as_f64()
        .expect("inner_width is a number") as f32;
    let expected = table_column_pixel_widths(&tree, viewport_width, table_id);
    assert!(
        !expected.is_empty(),
        "table_column_pixel_widths returned no columns for a real table"
    );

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

    let table_el = wrapper
        .query_selector("table")
        .expect("query_selector")
        .expect("Table must render a <table>");
    let first_child = table_el
        .first_element_child()
        .expect("<table> must have at least one child element");
    assert_eq!(
        first_child.tag_name().to_lowercase(),
        "colgroup",
        "<colgroup> must be the table's first child element"
    );
    let colgroup = first_child;

    let cols: Vec<web_sys::HtmlElement> = (0..expected.len())
        .map(|i| {
            colgroup
                .query_selector(&format!(":scope > col:nth-child({})", i + 1))
                .expect("query_selector")
                .unwrap_or_else(|| panic!("missing <col> #{}", i + 1))
                .dyn_into::<web_sys::HtmlElement>()
                .expect("col is an HtmlElement")
        })
        .collect();
    assert_eq!(cols.len(), expected.len(), "unexpected <col> count");

    for (i, (col, expected_width)) in cols.iter().zip(expected.iter()).enumerate() {
        let rendered = col
            .style()
            .get_property_value("width")
            .expect("get_property_value");
        let expected_text = format!("{expected_width}px");
        assert_eq!(
            rendered, expected_text,
            "<col> #{i}'s width must match table_column_pixel_widths's output exactly"
        );
    }
}
