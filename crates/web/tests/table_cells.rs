#![cfg(target_arch = "wasm32")]
//! Browser regression tests for `Table`/`TableCell` (#274; review round 2).
//!
//! Runs against the DOM, so it needs a real browser:
//! `wasm-pack test --headless --chrome crates/web` (or `--firefox`).

use mikui_core::components::{Mikui as CoreMikui, Table, TableCaption, TableCell, TableRow, Text};
use mikui_runtime::TextVariant;
use mikui_style::element::Paint;
use mikui_style::measured::shadcn_nova::table_cell::{
    CAPTION_FONT_SIZE, CAPTION_LINE_HEIGHT, CAPTION_MARGIN, CAPTION_TEXT_COLOR,
};
use mikui_style::recipe::{Color, Token};
use mikui_web::measure::table_column_pixel_widths;
use mikui_web::render::{render_tree, WebRendererRegistry};
use mikui_web::utils::document;
use std::cell::RefCell;
use std::rc::Rc;
use wasm_bindgen::JsCast;
use wasm_bindgen_test::*;

wasm_bindgen_test_configure!(run_in_browser);

/// Inject `mikui_web::DEFAULT_COMPONENT_CSS` as a real `<style>` element —
/// #274 review round 9's `rendered_cell_widths_match_f1_not_the_browsers_
/// fixed_layout_redistribution` and `a_hidden_cell_is_excluded_from_both_
/// f1s_plan_and_the_rendered_column_count` are the only tests in this file
/// that assert real rendered geometry (`getBoundingClientRect`) rather
/// than an element's own inline style string, so — unlike every other
/// test in this file — they need `.table`'s real `table-layout: fixed`/
/// `border-collapse: collapse` rules (and `.table-cell`'s padding) live
/// in the cascade, not just present as a string in `DEFAULT_COMPONENT_
/// CSS`'s source. `wasm-bindgen-test` runs every test in this file
/// against the same page, so this persists for the remainder of the
/// file's run — the same posture `transform_attrs.rs`'s own `inject_
/// default_css` (this crate's other real-CSS-cascade test file) already
/// takes.
fn inject_default_css(doc: &web_sys::Document) {
    let style = doc.create_element("style").expect("create style element");
    style.set_text_content(Some(mikui_web::DEFAULT_COMPONENT_CSS));
    doc.head()
        .expect("document head")
        .append_child(&style)
        .expect("append style");
}

/// Awaits one macrotask (a `setTimeout(0)`) — #274 review round 9's
/// `observe_table_resize` corrects a `Table`'s column plan against its
/// real container only once its `ResizeObserver` actually delivers a
/// notification, which the spec defers at least to the end of the
/// current layout pass, never synchronously within the call that
/// triggered it. A synchronous test body can only ever observe `render_
/// tree`'s *own*, pre-attachment, `window`-width-derived guess; awaiting
/// this at least once between mounting/resizing and asserting is what
/// actually lets that correction run first.
async fn next_tick() {
    let promise = js_sys::Promise::new(&mut |resolve, _reject| {
        web_sys::window()
            .expect("window")
            .set_timeout_with_callback_and_timeout_and_arguments_0(&resolve, 0)
            .expect("set_timeout");
    });
    wasm_bindgen_futures::JsFuture::from(promise)
        .await
        .expect("setTimeout promise");
}

/// Polls `check` once per [`next_tick`], up to 50 times (a few seconds
/// under CI's own, slower-and-more-variable headless Chrome — a fixed
/// two-tick wait flaked there even though it was reliable locally: a
/// `ResizeObserver` notification's delivery isn't pinned to any exact
/// number of macrotasks by spec, only "no earlier than the next animation
/// frame"), returning as soon as `check` passes so a fast environment
/// isn't slowed down. Panics with `message` if `check` never passes.
async fn wait_until(mut check: impl FnMut() -> bool, message: &str) {
    for _ in 0..50 {
        if check() {
            return;
        }
        next_tick().await;
    }
    assert!(check(), "{message}");
}

/// Counts a `<table>`'s own `<colgroup>` `<col>`s via repeated `:nth-
/// child` lookups — `query_selector_all`'s `NodeList` return type isn't
/// in this crate's `web-sys` feature list, and nothing else here needs
/// it, so this avoids a feature addition just for one browser test.
fn col_count(table_el: &web_sys::Element) -> usize {
    (1..)
        .take_while(|i| {
            table_el
                .query_selector(&format!(":scope > colgroup > col:nth-child({i})"))
                .ok()
                .flatten()
                .is_some()
        })
        .count()
}

/// Overrides `window.innerWidth` to `width`, saving the real descriptor
/// (once — a second call before [`restore_inner_width`] leaves the
/// *original* descriptor in place rather than overwriting it with the
/// mocked one) so breakpoint tests can pin the viewport to an exact,
/// known value instead of depending on the headless browser's own
/// (uncontrolled, CI-vs-local-divergent) window size.
fn mock_inner_width(width: f64) {
    js_sys::eval(&format!(
        "window.__mikuiRealInnerWidthDescriptor = window.__mikuiRealInnerWidthDescriptor \
         || Object.getOwnPropertyDescriptor(window, 'innerWidth') \
         || Object.getOwnPropertyDescriptor(Window.prototype, 'innerWidth');\n\
         Object.defineProperty(window, 'innerWidth', {{ configurable: true, value: {width} }});"
    ))
    .expect("eval: mock window.innerWidth");
}

/// Undoes [`mock_inner_width`], restoring the real `window.innerWidth`.
fn restore_inner_width() {
    js_sys::eval(
        "if (window.__mikuiRealInnerWidthDescriptor) {\n\
             Object.defineProperty(window, 'innerWidth', window.__mikuiRealInnerWidthDescriptor);\n\
             delete window.__mikuiRealInnerWidthDescriptor;\n\
         }",
    )
    .expect("eval: restore window.innerWidth");
}

/// Dispatches a real `resize` `Event` on `window` — the trigger
/// `install_steady_state_observer`'s own `window`-level listener reacts
/// to (#274 review round 10), independent of the table's `ResizeObserver`.
fn dispatch_window_resize() {
    js_sys::eval("window.dispatchEvent(new Event('resize'));").expect("eval: dispatch resize");
}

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
/// ask): unlike `mikui-graphics`/`mikui-console`, `mikui-web` renders a real
/// `<table>`/`<thead>`/`<tbody>`/`<tr>`/`<th>`/`<td>` tree. As of #274
/// review round 8, column widths are no longer left entirely to the
/// browser's own native table-layout algorithm — `render.rs`'s
/// `NodeKind::Table` arm emits an explicit `<colgroup>` of F1-negotiated
/// pixel widths and sets `table-layout: fixed`, the same shared layout
/// engine `mikui-graphics`/`mikui-console` both route through (see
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
                .cell(TableCell::text("a long first column of text").class("flex-1"))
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
        // As the browser stores it: it shortens a long fraction.
        let stored = document().create_element("col").expect("create_element");
        let stored = stored.dyn_into::<web_sys::HtmlElement>().expect("col");
        stored
            .style()
            .set_property("width", &format!("{expected_width}px"))
            .expect("set width");
        let expected_text = stored
            .style()
            .get_property_value("width")
            .expect("get_property_value");
        assert_eq!(
            rendered, expected_text,
            "<col> #{i}'s width must match table_column_pixel_widths's output exactly"
        );
    }
}

/// #274 review round 9: `table_column_pixel_widths_matches_the_rendered_
/// colgroup` (above) only ever checked the `<colgroup>`'s own inline
/// `style.width` string — which the review found was not the same as the
/// *actual rendered* cell widths: `.table`'s `width: 100%` left the
/// `<table>` itself wider than the sum of its columns whenever its real
/// container was wider than that sum, and CSS2.2's fixed-table-layout
/// algorithm (§17.5.2.1) redistributes that leftover space across every
/// column proportionally, silently overriding the very widths the
/// `<colgroup>` asked for. Reproduced with the review's own numbers: a
/// `w-10`/`w-20` pair (40px/80px) inside a 400px container. Asserts the
/// *rendered* geometry (`getBoundingClientRect`), not just the `<col>`
/// style strings `table_column_pixel_widths_matches_the_rendered_colgroup`
/// already covers.
#[wasm_bindgen_test]
fn rendered_cell_widths_match_f1_not_the_browsers_fixed_layout_redistribution() {
    let core = CoreMikui::new().child(
        // `max-w-*` keeps these columns narrower than their container.
        Table::new().row(
            TableRow::new()
                .cell(
                    TableCell::new()
                        .class("w-10 max-w-10")
                        .child(Text::new("A")),
                )
                .cell(
                    TableCell::new()
                        .class("w-20 max-w-20")
                        .child(Text::new("B")),
                ),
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
    assert_eq!(
        expected,
        vec![40.0, 80.0],
        "w-10/w-20 must resolve to 40px/80px"
    );

    let tree_rc = Rc::new(RefCell::new(tree));
    let doc = document();
    inject_default_css(&doc);
    let registry = WebRendererRegistry::with_defaults();
    let wrapper = {
        let tree_ref = tree_rc.borrow();
        render_tree(&tree_ref, &doc, &registry, "", &tree_rc).expect("render_tree")
    };
    // A 400px container, well wider than the 120px the columns actually
    // need — the exact shape of the review's own repro — so `.table`'s
    // `width: 100%` would resolve to 400px if nothing pinned it narrower.
    let container = doc.create_element("div").expect("create_element");
    container
        .dyn_ref::<web_sys::HtmlElement>()
        .expect("div is an HtmlElement")
        .style()
        .set_property("width", "400px")
        .expect("set width");
    container.append_child(&wrapper).expect("append wrapper");
    doc.body()
        .expect("document body")
        .append_child(&container)
        .expect("append container");

    let table_el = container
        .query_selector("table")
        .expect("query_selector")
        .expect("Table must render a <table>")
        .dyn_into::<web_sys::HtmlElement>()
        .expect("table is an HtmlElement");
    let table_width = table_el.get_bounding_client_rect().width();
    assert!(
        (table_width - 120.0).abs() < 2.0,
        "the <table> itself must be pinned to the sum of its columns \
         (120px), not left at the container's full 400px, got {table_width}px"
    );

    let cells = ["td:nth-of-type(1)", "td:nth-of-type(2)"];
    for (selector, expected_width) in cells.iter().zip(expected.iter()) {
        let cell = table_el
            .query_selector(selector)
            .expect("query_selector")
            .unwrap_or_else(|| panic!("missing {selector}"))
            .dyn_into::<web_sys::HtmlElement>()
            .expect("cell is an HtmlElement");
        let rendered = cell.get_bounding_client_rect().width();
        assert!(
            (rendered - *expected_width as f64).abs() < 2.0,
            "{selector}'s rendered width must match F1's {expected_width}px \
             (±2px for border-collapse rounding), got {rendered}px"
        );
    }
}

/// Without `flex-1` or `max-w-*` the browser shares the table's width, which
/// fills its container, among the written columns.
#[wasm_bindgen_test]
async fn a_plain_table_fills_its_container_with_its_columns_in_proportion() {
    let core = CoreMikui::new().child(
        Table::new().row(
            TableRow::new()
                .cell(TableCell::new().class("w-10").child(Text::new("A")))
                .cell(TableCell::new().class("w-20").child(Text::new("B"))),
        ),
    );
    let (tree, _unused_registry) = core.into_parts();
    let tree_rc = Rc::new(RefCell::new(tree));
    let doc = document();
    inject_default_css(&doc);
    let utilities = doc.create_element("style").expect("create style element");
    utilities.set_text_content(Some(".w-10 { width: 40px } .w-20 { width: 80px }"));
    doc.head().unwrap().append_child(&utilities).unwrap();
    let registry = WebRendererRegistry::with_defaults();
    let wrapper = {
        let tree_ref = tree_rc.borrow();
        render_tree(&tree_ref, &doc, &registry, "", &tree_rc).expect("render_tree")
    };
    // A 400px container, wider than the 120px the two columns write: they
    // share it in proportion.
    let container = doc.create_element("div").expect("create_element");
    container
        .dyn_ref::<web_sys::HtmlElement>()
        .expect("div is an HtmlElement")
        .style()
        .set_property("width", "400px")
        .expect("set width");
    container.append_child(&wrapper).expect("append wrapper");
    doc.body()
        .expect("document body")
        .append_child(&container)
        .expect("append container");

    let table_el = container
        .query_selector("table")
        .expect("query_selector")
        .expect("Table must render a <table>")
        .dyn_into::<web_sys::HtmlElement>()
        .expect("table is an HtmlElement");
    wait_until(
        || (table_el.get_bounding_client_rect().width() - 400.0).abs() < 2.0,
        "the <table> must fill its 400px container",
    )
    .await;

    let cells = ["td:nth-of-type(1)", "td:nth-of-type(2)"];
    for (selector, expected_width) in cells.iter().zip([400.0_f64 / 3.0, 800.0 / 3.0]) {
        let cell = table_el
            .query_selector(selector)
            .expect("query_selector")
            .unwrap_or_else(|| panic!("missing {selector}"))
            .dyn_into::<web_sys::HtmlElement>()
            .expect("cell is an HtmlElement");
        let rendered = cell.get_bounding_client_rect().width();
        assert!(
            (rendered - expected_width).abs() < 2.0,
            "{selector}'s rendered width must match F1's {expected_width}px \
             (±2px for border-collapse rounding), got {rendered}px"
        );
    }
    utilities.remove();
    container.remove();
}

/// #274 review round 9: a `hidden` `TableCell` (no responsive breakpoint)
/// used to still be emitted as an ordinary `<td>`, one column short of
/// `table_column_pixel_widths`'s own F1-filtered plan — shifting every
/// later column's width one `<col>` to the left of the `<td>` it was
/// meant for. `apply_table_plan` now sets `display: none` on exactly the
/// cells F1 itself excludes, which the browser's own table-layout
/// algorithm also excludes from column counting, keeping the two in
/// sync. `a_resize_recomputes_the_column_plan_against_the_real_container`
/// (below) covers the *dynamic* half of this fix (`observe_table_resize`
/// actually re-running when the available width changes); this test only
/// needs the mount-time plan to be correct.
#[wasm_bindgen_test]
fn a_hidden_cell_is_excluded_from_both_f1s_plan_and_the_rendered_column_count() {
    inject_default_css(&document());
    let core = CoreMikui::new().child(
        Table::new().class("w-20").row(
            TableRow::new()
                .cell(TableCell::new().class("hidden").child(Text::new("hidden")))
                .cell(
                    TableCell::new()
                        .class("w-20 max-w-20")
                        .child(Text::new("visible")),
                ),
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
    assert_eq!(
        expected,
        vec![80.0],
        "F1 must exclude the hidden cell entirely, leaving one 80px column"
    );

    let wrapper = render(
        CoreMikui::new().child(
            Table::new().class("w-20").row(
                TableRow::new()
                    .cell(TableCell::new().class("hidden").child(Text::new("hidden")))
                    .cell(
                        TableCell::new()
                            .class("w-20 max-w-20")
                            .child(Text::new("visible")),
                    ),
            ),
        ),
    );

    let check = |wrapper: &web_sys::Element| {
        let table_el = wrapper
            .query_selector("table")
            .expect("query_selector")
            .expect("Table must render a <table>");
        let cols: Vec<web_sys::HtmlElement> = (0..2)
            .filter_map(|i| {
                table_el
                    .query_selector(&format!(":scope > colgroup > col:nth-child({})", i + 1))
                    .ok()
                    .flatten()
            })
            .map(|c| c.dyn_into::<web_sys::HtmlElement>().expect("col"))
            .collect();
        assert_eq!(
            cols.len(),
            1,
            "the <colgroup> must have exactly one <col>, matching F1's \
             single-visible-column plan"
        );
        assert_eq!(cols[0].style().get_property_value("width").unwrap(), "80px");

        let hidden_cell = table_el
            .query_selector("td:nth-of-type(1)")
            .expect("query_selector")
            .expect("the hidden cell must still be emitted into the DOM")
            .dyn_into::<web_sys::HtmlElement>()
            .expect("td is an HtmlElement");
        assert_eq!(
            hidden_cell.style().get_property_value("display").unwrap(),
            "none",
            "the hidden cell must be display:none, not omitted or visible"
        );

        let visible_cell = table_el
            .query_selector("td:nth-of-type(2)")
            .expect("query_selector")
            .expect("the visible cell must be emitted")
            .dyn_into::<web_sys::HtmlElement>()
            .expect("td is an HtmlElement");
        let rendered = visible_cell.get_bounding_client_rect().width();
        assert!(
            (rendered - 80.0).abs() < 2.0,
            "the visible cell must render at F1's 80px, not shifted by \
             the hidden column's absence, got {rendered}px"
        );
    };
    check(&wrapper);
}

/// #274 review round 9 adversarial follow-up: this round's own first
/// attempt at the dynamic-resize fix still fed `apply_table_plan`
/// `window().inner_width()` as the table's "available width" — the same
/// source `render_tree`'s one-time mount-time snapshot already used —
/// which the review's own finding #4 never actually exercised, because
/// `.table`'s `width: 100%` happened to clamp the *rendered* table back
/// down to its real container regardless of what a too-wide `<colgroup>`
/// asked for. Pinning the table's own width to F1's column-width sum
/// (this round's fix for finding #4) removes that accidental clamp,
/// turning a wrong "available width" into a real overflow: two `flex-1`
/// cells in a 300px container rendered the `<table>` at roughly 750px
/// (the window's width, not the container's) before `observe_table_
/// plan`/`apply_table_plan` were changed to read the table's own real
/// available width instead. This test asserts that correction directly.
///
/// #274 review round 10: an earlier version of this test also widened
/// the *container* past `BREAKPOINT_MD_PX` and asserted a `hidden
/// md:block` cell became visible — which encoded review round 10's own
/// finding as the *expected* behavior (breakpoints must follow the real
/// viewport, never a container). That half moved to [`a_hidden_md_block_
/// cells_visibility_follows_the_viewport_not_its_container`] below,
/// which mocks `window.innerWidth` directly instead of depending on a
/// container's width standing in for it. This test keeps only the
/// sizing half, with no breakpoint-dependent cell at all.
#[wasm_bindgen_test]
async fn a_resize_recomputes_the_column_plan_against_the_real_container() {
    inject_default_css(&document());
    let core = CoreMikui::new().child(
        Table::new().row(
            TableRow::new()
                .cell(TableCell::new().class("flex-1").child(Text::new("A")))
                .cell(TableCell::new().class("flex-1").child(Text::new("B"))),
        ),
    );
    let (tree, _unused_registry) = core.into_parts();
    let tree_rc = Rc::new(RefCell::new(tree));
    let doc = document();
    let registry = WebRendererRegistry::with_defaults();
    let wrapper = {
        let tree_ref = tree_rc.borrow();
        render_tree(&tree_ref, &doc, &registry, "", &tree_rc).expect("render_tree")
    };
    let container = doc.create_element("div").expect("create_element");
    let container_style = container
        .dyn_ref::<web_sys::HtmlElement>()
        .expect("div is an HtmlElement")
        .style();
    container_style
        .set_property("width", "300px")
        .expect("set width");
    container.append_child(&wrapper).expect("append wrapper");
    doc.body()
        .expect("document body")
        .append_child(&container)
        .expect("append container");

    let table_el = wrapper
        .query_selector("table")
        .expect("query_selector")
        .expect("Table must render a <table>");

    // Let `observe_table_resize`'s first (attachment) notification run —
    // this is what corrects the mount-time, pre-attachment, `window`-
    // width-derived guess into one based on the real 300px container.
    // Polled, not a fixed tick count: a `ResizeObserver` notification's
    // delivery isn't pinned to any exact number of macrotasks by spec.
    wait_until(
        || table_el.get_bounding_client_rect().width() <= 300.0,
        "two flex-1 columns in a 300px container must not render wider \
         than their real container",
    )
    .await;
    let narrow_width = table_el.get_bounding_client_rect().width();

    // Widen the *container*, not the window — this is the gap a plain
    // `window` `resize` listener would have missed.
    container_style
        .set_property("width", "900px")
        .expect("set width");

    wait_until(
        || table_el.get_bounding_client_rect().width() > narrow_width + 20.0,
        "the table must actually grow once its real container does",
    )
    .await;
    let wide_width = table_el.get_bounding_client_rect().width();
    assert!(
        wide_width > narrow_width + 20.0,
        "the table must actually grow once its real container does \
         (narrow: {narrow_width}px, wide: {wide_width}px)"
    );
}

/// #274 review round 10: breakpoints are real CSS media queries —
/// Tailwind's `md:` is `@media (min-width: 768px)` — always resolved
/// against the real *viewport*, never a local container. An earlier
/// version of this round's own fix got this backwards: it reused the
/// table's real container width for breakpoint resolution too, which
/// hid a `hidden md:block` cell whenever its *container* was narrower
/// than 768px, even on a real 1024px-wide page. Mocks `window.
/// innerWidth` directly (via [`mock_inner_width`]) rather than depending
/// on the headless browser's own real, uncontrolled window size.
#[wasm_bindgen_test]
async fn a_hidden_md_block_cells_visibility_follows_the_viewport_not_its_container() {
    inject_default_css(&document());
    mock_inner_width(1024.0);

    let core = CoreMikui::new().child(
        Table::new().row(
            TableRow::new()
                .cell(TableCell::new().class("flex-1").child(Text::new("A")))
                .cell(
                    TableCell::new()
                        .class("hidden md:block")
                        .child(Text::new("B")),
                ),
        ),
    );
    let (tree, _unused_registry) = core.into_parts();
    let tree_rc = Rc::new(RefCell::new(tree));
    let doc = document();
    let registry = WebRendererRegistry::with_defaults();
    let wrapper = {
        let tree_ref = tree_rc.borrow();
        render_tree(&tree_ref, &doc, &registry, "", &tree_rc).expect("render_tree")
    };
    let container = doc.create_element("div").expect("create_element");
    let container_style = container
        .dyn_ref::<web_sys::HtmlElement>()
        .expect("div is an HtmlElement")
        .style();
    container_style
        .set_property("width", "300px")
        .expect("set width");
    container.append_child(&wrapper).expect("append wrapper");
    doc.body()
        .expect("document body")
        .append_child(&container)
        .expect("append container");

    let table_el = wrapper
        .query_selector("table")
        .expect("query_selector")
        .expect("Table must render a <table>");
    let responsive_cell = table_el
        .query_selector("td:nth-child(2)")
        .expect("query_selector")
        .expect("responsive cell");
    let cell_display = || {
        web_sys::window()
            .unwrap()
            .get_computed_style(&responsive_cell)
            .unwrap()
            .unwrap()
            .get_property_value("display")
            .unwrap()
    };

    // A 1024px mocked viewport must keep the `md:block` cell visible
    // even though its real container is only 300px wide.
    wait_until(
        || col_count(&table_el) == 2,
        "a 1024px viewport must keep `md:block` visible even inside a \
         300px container",
    )
    .await;
    assert_ne!(cell_display(), "none", "the planned column must be visible");

    // Resize only the *container* — visibility must not change, since
    // the (mocked) viewport width hasn't.
    container_style
        .set_property("width", "150px")
        .expect("set width");
    for _ in 0..10 {
        next_tick().await;
    }
    assert_eq!(
        col_count(&table_el),
        2,
        "resizing only the container must not hide `md:block` — \
         breakpoints follow the viewport, not the container"
    );

    // Mock a narrow viewport and dispatch a real `resize` `Event` —
    // proving the `window`-level listener alone picks this up, since
    // the container's own width isn't changing again here.
    mock_inner_width(500.0);
    dispatch_window_resize();
    wait_until(
        || col_count(&table_el) == 1,
        "a 500px mocked viewport, announced via a real `resize` event, \
         must hide `md:block` even though the container's own width \
         never changed",
    )
    .await;
    assert_eq!(cell_display(), "none", "the excluded column must be hidden");

    mock_inner_width(1024.0);
    dispatch_window_resize();
    wait_until(
        || col_count(&table_el) == 2,
        "the responsive column returns",
    )
    .await;
    assert_ne!(cell_display(), "none", "resizing back must reveal the cell");

    restore_inner_width();
}

/// Keep one observer through attachment and later parent resizes.
#[wasm_bindgen_test]
async fn table_attachment_and_parent_resizes_reuse_the_same_observer() {
    inject_default_css(&document());
    js_sys::eval(
        "window.__mikuiResizeObserverCount = 0;\n\
         window.__mikuiOriginalResizeObserver = window.ResizeObserver;\n\
         window.ResizeObserver = function(callback) {\n\
             window.__mikuiResizeObserverCount += 1;\n\
             return new window.__mikuiOriginalResizeObserver(callback);\n\
         };",
    )
    .expect("eval: install counting ResizeObserver shim");

    let core = CoreMikui::new().child(
        Table::new().row(
            TableRow::new()
                .cell(TableCell::new().class("flex-1").child(Text::new("A")))
                .cell(TableCell::new().class("flex-1").child(Text::new("B"))),
        ),
    );
    let (tree, _unused_registry) = core.into_parts();
    let tree_rc = Rc::new(RefCell::new(tree));
    let doc = document();
    let registry = WebRendererRegistry::with_defaults();
    let wrapper = {
        let tree_ref = tree_rc.borrow();
        render_tree(&tree_ref, &doc, &registry, "", &tree_rc).expect("render_tree")
    };
    let container = doc.create_element("div").expect("create_element");
    let container_style = container
        .dyn_ref::<web_sys::HtmlElement>()
        .expect("div is an HtmlElement")
        .style();
    container_style
        .set_property("width", "300px")
        .expect("set width");
    container.append_child(&wrapper).expect("append wrapper");
    doc.body()
        .expect("document body")
        .append_child(&container)
        .expect("append container");

    let table_el = wrapper
        .query_selector("table")
        .expect("query_selector")
        .expect("Table must render a <table>");

    let read_count = || -> f64 {
        js_sys::eval("window.__mikuiResizeObserverCount")
            .expect("eval: read count")
            .as_f64()
            .expect("count is a number")
    };

    for width in [300.0, 500.0, 300.0, 700.0, 300.0] {
        container_style
            .set_property("width", &format!("{width}px"))
            .expect("set width");
        wait_until(
            || (table_el.get_bounding_client_rect().width() - width).abs() < 1.0,
            "the observer must update the table after attachment and parent resizes",
        )
        .await;
        assert_eq!(read_count(), 1.0, "table must reuse its original observer");
    }

    js_sys::eval("window.ResizeObserver = window.__mikuiOriginalResizeObserver;")
        .expect("eval: restore real ResizeObserver");
}

#[wasm_bindgen_test]
fn unstyled_table_cells_fit_a_wide_glyph_at_default_and_larger_root_font_sizes() {
    let doc = document();
    inject_default_css(&doc);
    let html = doc.document_element().expect("document element");
    let style = html.unchecked_ref::<web_sys::HtmlElement>().style();
    let original_font_size = style
        .get_property_value("font-size")
        .expect("inline font size");
    let original_priority = style.get_property_priority("font-size");

    let host = doc.create_element("div").expect("create host");
    host.set_id("table-font-test-host");
    doc.body()
        .expect("body")
        .append_child(&host)
        .expect("mount host");
    let renderer = mikui_web::renderer::WebRenderer::new("table-font-test-host").expect("renderer");
    style
        .set_property("font-size", "16px")
        .expect("set initial root size");

    // `max-w-*` asks for a column plan, which leaves the column at its content.
    let wrapper = render(
        CoreMikui::new()
            .child(Table::new().row(TableRow::new().cell(TableCell::text("W").class("max-w-40")))),
    );
    renderer
        .append_child(&wrapper)
        .expect("mount table in host");
    let cell = wrapper.query_selector("td").unwrap().expect("table cell");
    let plan = wrapper.query_selector("table[data-mikui-columns] > colgroup");
    assert!(plan.unwrap().is_some(), "the column must be a planned one");
    let text = cell.first_element_child().expect("text element");
    let text_range = doc.create_range().expect("create text range");
    text_range.select_node_contents(&text).expect("select text");

    let mut measurements = Vec::new();
    for root_size in [16, 24] {
        if root_size == 24 {
            style
                .set_property("font-size", "24px")
                .expect("enlarge root font");
            dispatch_window_resize();
        }
        let window = web_sys::window().expect("window");
        let computed = window
            .get_computed_style(&cell)
            .unwrap()
            .expect("cell style");
        let px = |name| {
            computed
                .get_property_value(name)
                .unwrap()
                .strip_suffix("px")
                .unwrap()
                .parse::<f64>()
                .unwrap()
        };
        let padding = px("padding-left") + px("padding-right");
        let content_width = cell.get_bounding_client_rect().width() - padding;
        let glyph_width = text_range.get_bounding_client_rect().width();
        measurements.push((root_size, padding, content_width, glyph_width));
    }
    renderer.clear();
    host.remove();
    style
        .set_property_with_priority("font-size", &original_font_size, &original_priority)
        .expect("restore root font size");

    for (root_size, padding, content_width, glyph_width) in measurements {
        assert_eq!(padding, f64::from(root_size));
        assert!(
            glyph_width > 0.0 && glyph_width <= content_width + 0.1,
            "at a {root_size}px root, the {glyph_width}px glyph must fit the {content_width}px content box"
        );
    }
}

#[wasm_bindgen_test]
async fn clearing_and_remounting_releases_table_resize_subscriptions_synchronously() {
    use mikui_web::renderer::WebRenderer;

    let doc = document();
    let host = doc.create_element("div").expect("create host");
    host.set_id("table-lifecycle-host");
    doc.body()
        .expect("body")
        .append_child(&host)
        .expect("mount host");

    // Track the actual listener identities and live observers. Record the
    // observer targets so the second cycle can verify that the parent is watched.
    js_sys::eval(
        r"
         const key = '__mikuiTableResizeTest';
         const originalAdd = window.addEventListener;
         const originalRemove = window.removeEventListener;
         const OriginalObserver = window.ResizeObserver;
         const listeners = new Set();
         const observers = new Map();
         window.addEventListener = function(type, callback, options) {
             if (type === 'resize') listeners.add(callback);
             return originalAdd.call(this, type, callback, options);
         };
         window.removeEventListener = function(type, callback, options) {
             if (type === 'resize') listeners.delete(callback);
             return originalRemove.call(this, type, callback, options);
         };
         window.ResizeObserver = class extends OriginalObserver {
             observe(target) {
                 if (!observers.has(this)) observers.set(this, new Set());
                 observers.get(this).add(target);
                 super.observe(target);
             }
             disconnect() { observers.delete(this); super.disconnect(); }
         };
         window[key] = {listeners, observers, restore() {
             window.addEventListener = originalAdd;
             window.removeEventListener = originalRemove;
             window.ResizeObserver = OriginalObserver;
             delete window[key];
         }};
        ",
    )
    .expect("instrument resize subscriptions");

    let read = |expression| js_sys::eval(expression).expect("read resize subscription state");
    for wait_for_parent in [false, true] {
        let renderer = WebRenderer::new("table-lifecycle-host").expect("renderer");
        let core =
            CoreMikui::new().child(Table::new().row(TableRow::new().cell(TableCell::text("A"))));
        let (tree, _) = core.into_parts();
        let owner = Rc::new(RefCell::new(tree));
        let weak_owner = Rc::downgrade(&owner);
        let wrapper = render_tree(
            &owner.borrow(),
            &doc,
            &WebRendererRegistry::with_defaults(),
            "",
            &owner,
        )
        .expect("render table");
        drop(owner);
        renderer.append_child(&wrapper).expect("append table");
        drop(renderer);

        if wait_for_parent {
            wait_until(
                || read("[...window.__mikuiTableResizeTest.observers.values()].some(targets => targets.size === 2)")
                    .as_bool() == Some(true),
                "the observer must start watching the table's parent",
            )
            .await;
        }
        assert_eq!(
            read("window.__mikuiTableResizeTest.listeners.size").as_f64(),
            Some(1.0)
        );
        assert_eq!(
            read("window.__mikuiTableResizeTest.observers.size").as_f64(),
            Some(1.0)
        );
        assert!(weak_owner.upgrade().is_some());

        WebRenderer::new("table-lifecycle-host")
            .expect("new renderer")
            .clear();
        assert_eq!(
            read("window.__mikuiTableResizeTest.listeners.size").as_f64(),
            Some(0.0)
        );
        assert_eq!(
            read("window.__mikuiTableResizeTest.observers.size").as_f64(),
            Some(0.0)
        );
        assert!(
            weak_owner.upgrade().is_none(),
            "clear must release the AppTree"
        );
        assert!(!wrapper.is_connected());
    }

    host.remove();
    js_sys::eval("window.__mikuiTableResizeTest.restore();").expect("restore resize APIs");
}

/// `colspan` is written only above 1, follows the tree in place, and leaves
/// each `<col>` as it was.
#[wasm_bindgen_test]
async fn a_cell_over_several_columns_has_a_colspan_that_follows_the_tree() {
    let core = CoreMikui::new().child(
        Table::new()
            .row(
                TableRow::new()
                    .cell(TableCell::text("a").class("flex-1"))
                    .cell(TableCell::text("b"))
                    .cell(TableCell::text("c"))
                    .cell(TableCell::text("d")),
            )
            .footer_row(
                TableRow::new()
                    .cell(TableCell::text("Total").col_span(3))
                    .cell(TableCell::text("e")),
            ),
    );
    let (tree, _unused_registry) = core.into_parts();
    let tree_rc = Rc::new(RefCell::new(tree));
    let doc = document();
    inject_default_css(&doc);
    let registry = WebRendererRegistry::with_defaults();
    let wrapper = render_tree(&tree_rc.borrow(), &doc, &registry, "", &tree_rc).expect("render");
    doc.body()
        .expect("document body")
        .append_child(&wrapper)
        .expect("append wrapper");

    let find = |selector: &str| {
        wrapper
            .query_selector(selector)
            .expect("query_selector")
            .expect("an element")
    };
    let table = find("table");
    let total = find("tfoot td");
    let last = find("tfoot td:nth-child(2)");
    assert_eq!(total.get_attribute("colspan").as_deref(), Some("3"));
    assert_eq!(last.get_attribute("colspan"), None);
    assert_eq!(col_count(&table), 4);
    let width = |el: &web_sys::Element| el.get_bounding_client_rect().width();
    let spanned: f64 = (1..=3)
        .map(|i| width(&find(&format!("tbody td:nth-child({i})"))))
        .sum();
    assert!((width(&total) - spanned).abs() < 0.1, "{}", width(&total));

    let cell = {
        let tree = tree_rc.borrow();
        let found = tree.nodes().find_map(|node| match &node.kind {
            mikui_runtime::NodeKind::TableCell(props) if props.col_span == 3 => Some(node.id),
            _ => None,
        });
        found.expect("the spanning cell")
    };
    for (columns, attribute, cols) in [(1, None, 4), (3, Some("3"), 4), (5, Some("5"), 6)] {
        tree_rc.borrow_mut().set_table_cell_col_span(cell, columns);
        dispatch_window_resize();
        wait_until(
            || total.get_attribute("colspan").as_deref() == attribute && col_count(&table) == cols,
            "the colspan and the columns follow the tree",
        )
        .await;
    }
    wrapper.remove();
}

/// A caption is the table's own `<caption>`, and takes no place among the
/// columns or the rows.
#[wasm_bindgen_test]
async fn a_caption_leaves_the_columns_and_rows_alone() {
    let core = CoreMikui::new().child(
        Table::new()
            .row(
                TableRow::new()
                    .cell(TableCell::text("a").class("flex-1"))
                    .cell(TableCell::text("b")),
            )
            .caption("Invoices"),
    );
    inject_default_css(&document());
    let wrapper = render(core);
    next_tick().await;

    let find = |selector: &str| wrapper.query_selector(selector).expect("query_selector");
    let table = find("table").expect("a table");
    assert_eq!(col_count(&table), 2);
    assert_eq!(children(&table), ["CAPTION", "COLGROUP", "TBODY"]);
    let caption = find("table > caption[data-slot=table-caption]").expect("a caption");
    assert_eq!(caption.text_content().as_deref(), Some("Invoices"));
    // The element names the table: a copy of its text would go stale.
    assert_eq!(table.get_attribute("aria-label"), None);
    let cells = wrapper.query_selector_all("tbody td").expect("cells");
    assert_eq!(cells.length(), 2);
    wrapper.remove();
}

fn children(el: &web_sys::Element) -> Vec<String> {
    let all = el.children();
    (0..all.length())
        .filter_map(|i| all.item(i))
        .map(|child| child.tag_name())
        .collect()
}

#[wasm_bindgen_test]
fn a_caption_stays_first_through_every_change_of_a_mounted_table() {
    let (tree, _) = CoreMikui::new()
        .child(
            Table::new()
                .header(TableRow::new().cell(TableCell::text("head").class("flex-1")))
                .row(TableRow::new().cell(TableCell::text("body"))),
        )
        .into_parts();
    let tree = Rc::new(RefCell::new(tree));
    let registry = WebRendererRegistry::with_defaults();
    let wrapper =
        render_tree(&tree.borrow(), &document(), &registry, "", &tree).expect("render_tree");
    document().body().unwrap().append_child(&wrapper).unwrap();
    let table = wrapper.query_selector("table").unwrap().expect("a table");
    let root = tree.borrow().root();
    let table_id = tree.borrow().get(root).unwrap().children[0];

    let plain = ["COLGROUP", "THEAD", "TBODY"];
    let captioned = ["CAPTION", "COLGROUP", "THEAD", "TBODY"];
    let caption = || table.query_selector(":scope > caption").unwrap();
    let replan = |expected: &[&str], step: &str| {
        // Twice: the second plan meets what the first one left.
        for _ in 0..2 {
            dispatch_window_resize();
            assert_eq!(children(&table), expected, "{step}");
        }
        assert_eq!(col_count(&table), 1, "{step}");
        for section in ["thead", "tbody"] {
            let row = table.query_selector(&format!("{section} > tr")).unwrap();
            assert!(!row.expect("a row").has_attribute("hidden"), "{step}");
        }
    };
    replan(&plain, "no caption");

    let id = {
        let mut tree = tree.borrow_mut();
        // Pushed last, so the tree has it behind the sections.
        let id = tree.push_table_caption(table_id, "").unwrap();
        tree.push_text(id, "added", TextVariant::Body, "").unwrap();
        id
    };
    replan(&captioned, "added");
    let element = caption().expect("a caption");
    assert_eq!(element.text_content().as_deref(), Some("added"));

    tree.borrow_mut().set_class(id, "text-lg").unwrap();
    replan(&captioned, "class changed");
    assert_eq!(
        caption().unwrap().get_attribute("class").as_deref(),
        Some("text-lg")
    );

    tree.borrow_mut().set_class(id, "hidden").unwrap();
    replan(&captioned, "hidden");
    assert!(caption().unwrap().has_attribute("hidden"));

    tree.borrow_mut().set_class(id, "").unwrap();
    replan(&captioned, "shown");
    let element = caption().unwrap();
    assert!(!element.has_attribute("hidden") && !element.has_attribute("class"));

    tree.borrow_mut().remove_node(id);
    replan(&plain, "removed");
    wrapper.remove();
}

#[wasm_bindgen_test]
fn a_tables_own_name_is_its_label_over_the_caption() {
    let mut core = CoreMikui::new().child(Table::new().caption("Invoices"));
    let table_id = core.tree().get(core.tree().root()).unwrap().children[0];
    core.tree_mut().set_presentation(
        table_id,
        mikui_runtime::view_geometry::ElementAttributes(vec![("aria-label", "Bills".into())]),
    );
    let wrapper = render(core);
    let table = wrapper.query_selector("table").unwrap().expect("a table");
    assert_eq!(table.get_attribute("aria-label").as_deref(), Some("Bills"));
    wrapper.remove();
}

#[wasm_bindgen_test]
fn a_table_with_only_a_caption_has_it_first() {
    let wrapper = render(CoreMikui::new().child(Table::new().caption("alone")));
    let table = wrapper.query_selector("table").unwrap().expect("a table");
    for _ in 0..2 {
        dispatch_window_resize();
        assert_eq!(children(&table), ["CAPTION"]);
    }
    assert_eq!(table.text_content().as_deref(), Some("alone"));
    wrapper.remove();
}

/// What an application's utility layer says, which follows `mikui-defaults`.
const UTILITIES: &str = "@layer utilities {
  .mt-2 { margin-top: 8px; }
  .text-left { text-align: left; }
  .text-right { text-align: right; }
  .whitespace-normal { white-space: normal; }
  .whitespace-nowrap { white-space: nowrap; }
  .font-normal { font-weight: 400; }
  .font-bold { font-weight: 700; }
  .text-lg { font-size: 18px; line-height: 28px; }
  .text-primary { color: rgb(7, 8, 9); }
}";

fn computed(el: &web_sys::Element, property: &str) -> String {
    web_sys::window()
        .unwrap()
        .get_computed_style(el)
        .unwrap()
        .expect("a style")
        .get_property_value(property)
        .unwrap()
}

/// Table classes, caption classes, and what differs from a plain caption.
type Case = (
    &'static str,
    &'static str,
    &'static [(&'static str, &'static str)],
);

#[wasm_bindgen_test]
fn a_caption_has_the_measured_style_and_its_own_classes_win() {
    assert!(matches!(
        CAPTION_TEXT_COLOR,
        Paint::Themed {
            light: Color::Token(Token::MutedForeground),
            dark: Color::Token(Token::MutedForeground),
        }
    ));
    let doc = document();
    inject_default_css(&doc);

    // The sheet's own size rule, before an application says anything.
    let wrapper = render(
        CoreMikui::new()
            .child(Table::new().caption(TableCaption::text("caption").class("text-lg"))),
    );
    for selector in ["caption", "caption p"] {
        let el = wrapper.query_selector(selector).unwrap().expect(selector);
        assert_eq!(computed(&el, "font-size"), "18px", "{selector}");
        assert_eq!(computed(&el, "line-height"), "28px", "{selector}");
    }
    wrapper.remove();

    let utilities = doc.create_element("style").unwrap();
    utilities.set_text_content(Some(UTILITIES));
    doc.head().unwrap().append_child(&utilities).unwrap();

    let size = format!("{CAPTION_FONT_SIZE}px");
    let line = format!("{CAPTION_LINE_HEIGHT}px");
    let gap = format!("{}px", CAPTION_MARGIN.top);
    let cases: &[Case] = &[
        ("", "", &[]),
        ("text-lg text-left text-primary", "", &[]),
        ("text-right", "", &[]),
        (
            "font-bold whitespace-normal",
            "",
            &[("font-weight", "700"), ("white-space", "normal")],
        ),
        (
            "font-bold whitespace-nowrap",
            "mt-2 text-left font-normal whitespace-normal",
            &[
                ("margin-top", "8px"),
                ("text-align", "left"),
                ("white-space", "normal"),
            ],
        ),
        ("", "text-right", &[("text-align", "right")]),
        (
            "",
            "text-lg text-primary",
            &[
                ("font-size", "18px"),
                ("line-height", "28px"),
                ("color", "rgb(7, 8, 9)"),
            ],
        ),
    ];
    for (theme, muted) in [("", "rgb(1, 2, 3)"), ("dark", "rgb(4, 5, 6)")] {
        for (table_class, class, differs) in cases {
            let wrapper = render(
                CoreMikui::new().child(
                    Table::new()
                        .class(*table_class)
                        .row(TableRow::new().cell(TableCell::text("cell")))
                        .caption(TableCaption::text("caption").class(*class)),
                ),
            );
            wrapper.set_class_name(theme);
            wrapper
                .set_attribute("style", &format!("--muted-foreground: {muted}"))
                .unwrap();
            let caption = wrapper.query_selector("caption").unwrap().expect("caption");
            let text = wrapper.query_selector("caption p").unwrap().expect("text");
            let plain = [
                ("margin-top", gap.as_str()),
                ("font-size", size.as_str()),
                ("line-height", line.as_str()),
                ("color", muted),
                ("text-align", "-webkit-center"),
                ("font-weight", "400"),
                ("white-space", "normal"),
            ];
            for (property, value) in plain {
                let value = differs
                    .iter()
                    .find(|(name, _)| *name == property)
                    .map_or(value, |(_, other)| other);
                let case = format!("{theme} {table_class:?} {class:?} {property}");
                assert_eq!(computed(&caption, property), value, "{case}");
                if property != "margin-top" {
                    assert_eq!(computed(&text, property), value, "text of {case}");
                }
            }
            for property in ["margin-right", "margin-bottom", "margin-left"] {
                assert_eq!(computed(&caption, property), "0px", "{property}");
            }
            assert_eq!(computed(&text, "margin-top"), "0px");
            wrapper.remove();
        }
    }
    utilities.remove();
}

#[wasm_bindgen_test]
fn a_caption_is_under_the_rows_as_wide_as_the_table_and_names_it() {
    inject_default_css(&document());
    let wrapper = render(
        CoreMikui::new().child(
            Table::new()
                .header(TableRow::new().cell(TableCell::text("a head of some width")))
                .row(TableRow::new().cell(TableCell::text("a cell")))
                .caption("Invoices"),
        ),
    );
    let find = |selector: &str| wrapper.query_selector(selector).unwrap().expect(selector);
    let [table, caption, row] = ["table", "caption", "tbody tr"].map(find);
    let table_box = table.get_bounding_client_rect();
    let caption_box = caption.get_bounding_client_rect();
    let row_box = row.get_bounding_client_rect();
    let below = caption_box.top() - row_box.bottom();
    assert!(
        (below - f64::from(CAPTION_MARGIN.top)).abs() <= 0.5,
        "{below}"
    );
    assert_eq!(caption_box.height(), f64::from(CAPTION_LINE_HEIGHT));
    assert_eq!(caption_box.width(), table_box.width());
    assert_eq!(caption_box.left(), table_box.left());

    let named = js_sys::Reflect::get(&table, &"caption".into()).unwrap();
    assert!(js_sys::Object::is(&named, &caption), "{named:?}");
    assert!(!table.has_attribute("aria-label") && !table.has_attribute("aria-labelledby"));
    wrapper.remove();
}

/// As on the canvas: a class above a head's cell leaves its type alone, and one
/// on the table leaves the footer's weight.
#[wasm_bindgen_test]
fn a_head_and_the_footer_keep_their_type_under_classes_further_out() {
    let doc = document();
    inject_default_css(&doc);
    let utilities = doc.create_element("style").unwrap();
    utilities.set_text_content(Some(UTILITIES));
    doc.head().unwrap().append_child(&utilities).unwrap();
    let classes = "font-bold text-right text-primary";
    let wrapper = render(
        CoreMikui::new().child(
            Table::new()
                .class("font-bold")
                .header(
                    TableRow::new()
                        .class(classes)
                        .cell(TableCell::header_text("head"))
                        .cell(TableCell::header_text("own").class(classes)),
                )
                .footer_row(TableRow::new().cell(TableCell::text("foot"))),
        ),
    );
    let find = |selector: &str| wrapper.query_selector(selector).unwrap().expect(selector);
    let head = find("thead th:first-child");
    let own = find("thead th:last-child");
    assert_eq!(computed(&head, "font-weight"), "500");
    assert_eq!(computed(&head, "text-align"), "start");
    assert_ne!(computed(&head, "color"), "rgb(7, 8, 9)");
    assert_eq!(computed(&own, "font-weight"), "700");
    assert_eq!(computed(&own, "text-align"), "right");
    assert_eq!(computed(&own, "color"), "rgb(7, 8, 9)");
    assert_eq!(computed(&find("tfoot td"), "font-weight"), "500");
    wrapper.remove();
    utilities.remove();
}
