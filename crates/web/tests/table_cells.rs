#![cfg(target_arch = "wasm32")]
//! Browser regression tests for `Table`/`TableCell` (#274; review round 2).
//!
//! Runs against the DOM, so it needs a real browser:
//! `wasm-pack test --headless --chrome crates/web` (or `--firefox`).

use mikui_core::components::{Mikui as CoreMikui, Table, TableCell, TableRow, Text};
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
        Table::new().row(
            TableRow::new()
                .cell(TableCell::new().class("w-10").child(Text::new("A")))
                .cell(TableCell::new().class("w-20").child(Text::new("B"))),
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
        Table::new().row(
            TableRow::new()
                .cell(TableCell::new().class("hidden").child(Text::new("hidden")))
                .cell(TableCell::new().class("w-20").child(Text::new("visible"))),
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
            Table::new().row(
                TableRow::new()
                    .cell(TableCell::new().class("hidden").child(Text::new("hidden")))
                    .cell(TableCell::new().class("w-20").child(Text::new("visible"))),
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
/// parent's `client_width` instead. This test asserts that correction
/// directly, and additionally proves `observe_table_resize`'s `Resize
/// Observer` reacts to the *container* changing size, not just the
/// window — a `hidden md:block` cell (hidden below `BREAKPOINT_MD_PX`,
/// visible at/above it) starts out excluded in a 300px container, then
/// the container itself (not the window) widens past the breakpoint,
/// and the column plan must pick up both the new width *and* the newly
/// visible column without any further event dispatch.
#[wasm_bindgen_test]
async fn a_resize_recomputes_the_column_plan_against_the_real_container() {
    inject_default_css(&document());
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

    // Let `observe_table_resize`'s first (attachment) notification run —
    // this is what corrects the mount-time, pre-attachment, `window`-
    // width-derived guess into one based on the real 300px container.
    // Polled, not a fixed tick count: a `ResizeObserver` notification's
    // delivery isn't pinned to any exact number of macrotasks by spec.
    // Waits on *both* the column count and the rendered width together —
    // the column count alone can pass under the uncorrected, window-
    // derived guess too (if the window itself happens to be narrower
    // than `BREAKPOINT_MD_PX`), which would return before the width
    // correction (the actual point of this test) has had a chance to run.
    wait_until(
        || col_count(&table_el) == 1 && table_el.get_bounding_client_rect().width() <= 300.0,
        "below `BREAKPOINT_MD_PX`, the `hidden md:block` cell must still \
         be excluded, leaving one column, and a single `flex-1` column in \
         a 300px container must not render wider than its real container",
    )
    .await;
    let narrow_width = table_el.get_bounding_client_rect().width();

    // Widen the *container*, not the window — this is the gap a plain
    // `window` `resize` listener would have missed.
    container_style
        .set_property("width", "900px")
        .expect("set width");

    wait_until(
        || col_count(&table_el) == 2,
        "at/above `BREAKPOINT_MD_PX` the `md:block` cell must become \
         visible, adding its column back to the plan",
    )
    .await;
    let second_cell = table_el
        .query_selector("td:nth-of-type(2)")
        .expect("query_selector")
        .expect("the md:block cell must now be in the plan")
        .dyn_into::<web_sys::HtmlElement>()
        .expect("td is an HtmlElement");
    assert_eq!(
        second_cell.style().get_property_value("display").unwrap(),
        "",
        "the md:block cell must no longer be display:none once visible"
    );
    let wide_width = table_el.get_bounding_client_rect().width();
    assert!(
        wide_width > narrow_width + 20.0,
        "the table must actually grow once its real container does \
         (narrow: {narrow_width}px, wide: {wide_width}px)"
    );
}
