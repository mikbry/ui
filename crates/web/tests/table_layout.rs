#![cfg(target_arch = "wasm32")]
//! What the browser lays out in a Table: its columns, width, sides and padding.

use mikui_core::components::{Checkbox, Mikui, Table, TableCell, TableRow, Text, View};
use mikui_runtime::{AppTree, NodeId};
use mikui_web::render::{render_tree, WebRendererRegistry};
use mikui_web::utils::document;
use std::{cell::RefCell, rc::Rc};
use wasm_bindgen::JsCast;
use wasm_bindgen_test::*;
use web_sys::{Element, Event};

wasm_bindgen_test_configure!(run_in_browser);

/// The utilities an app brings, which win over the component sheet.
const UTILITIES: &str = "p { margin: 0 }
.flex { display: flex } .flex-col { flex-direction: column }
.items-center { align-items: center } .shrink-0 { flex-shrink: 0 }
.w-25 { width: 100px } .max-w-25 { max-width: 100px } .w-max { width: max-content }
.w-8 { width: 32px } .p-4 { padding: 16px }";

struct Mounted {
    tree: Rc<RefCell<AppTree>>,
    host: Element,
    sheets: [Element; 2],
}

impl Drop for Mounted {
    fn drop(&mut self) {
        self.host.remove();
        for sheet in &self.sheets {
            sheet.remove();
        }
    }
}

impl Mounted {
    fn new(app: Mikui, direction: &str) -> Self {
        let doc = document();
        let sheets = [mikui_web::DEFAULT_COMPONENT_CSS, UTILITIES].map(|css| {
            let sheet = doc.create_element("style").unwrap();
            sheet.set_text_content(Some(css));
            doc.head().unwrap().append_child(&sheet).unwrap();
            sheet
        });
        let tree = Rc::new(RefCell::new(app.into_parts().0));
        let wrapper = render_tree(
            &tree.borrow(),
            &doc,
            &WebRendererRegistry::with_defaults(),
            "",
            &tree,
        )
        .unwrap();
        let host = doc.create_element("div").unwrap();
        host.set_attribute("style", "width: 600px").unwrap();
        host.set_attribute("dir", direction).unwrap();
        host.append_child(&wrapper).unwrap();
        doc.body().unwrap().append_child(&host).unwrap();
        Self { tree, host, sheets }
    }

    fn all(&self, selector: &str) -> Vec<Element> {
        let found = self.host.query_selector_all(selector).unwrap();
        (0..found.length())
            .map(|i| found.item(i).unwrap().unchecked_into())
            .collect()
    }

    fn one(&self, selector: &str) -> Element {
        self.all(selector).into_iter().next().expect(selector)
    }
}

fn computed(el: &Element, property: &str) -> String {
    web_sys::window()
        .unwrap()
        .get_computed_style(el)
        .unwrap()
        .unwrap()
        .get_property_value(property)
        .unwrap()
}

fn width(el: &Element) -> f64 {
    el.get_bounding_client_rect().width()
}

/// The space left of and right of the text of `el` inside its cell.
fn gaps(mounted: &Mounted, selector: &str) -> (f64, f64) {
    let el = mounted.one(selector);
    let cell = el.closest("td, th").unwrap().expect("a cell");
    let range = document().create_range().unwrap();
    range.select_node_contents(&el).unwrap();
    let text = range.get_bounding_client_rect();
    let cell = cell.get_bounding_client_rect();
    (text.left() - cell.left(), cell.right() - text.right())
}

fn resize() {
    web_sys::window()
        .unwrap()
        .dispatch_event(&Event::new("resize").unwrap())
        .unwrap();
}

fn two_columns(first: &str, second: &str) -> Table {
    Table::new().row(
        TableRow::new()
            .cell(TableCell::text("a").class(first))
            .cell(TableCell::text("a much longer column of text").class(second)),
    )
}

fn assert_left_to_the_browser(mounted: &Mounted) {
    let table = mounted.one("table");
    assert!(mounted.all("colgroup").is_empty(), "no colgroup");
    let inline = table.unchecked_ref::<web_sys::HtmlElement>().style();
    assert_eq!(inline.get_property_value("width").unwrap(), "");
    assert!(!table.has_attribute("data-mikui-columns"));
    assert_eq!(computed(&table, "table-layout"), "auto");
    for cell in mounted.all("td") {
        assert_eq!(computed(&cell, "overflow"), "visible");
        assert_eq!(computed(&cell, "text-overflow"), "clip");
    }
}

fn assert_planned(mounted: &Mounted) {
    let table = mounted.one("table");
    assert_eq!(mounted.all("col").len(), 2);
    let inline = table.unchecked_ref::<web_sys::HtmlElement>().style();
    assert_ne!(inline.get_property_value("width").unwrap(), "");
    assert!(table.has_attribute("data-mikui-columns"));
    assert_eq!(computed(&table, "table-layout"), "fixed");
    for cell in mounted.all("td") {
        assert_eq!(computed(&cell, "overflow"), "hidden");
        assert_eq!(computed(&cell, "text-overflow"), "ellipsis");
    }
}

#[wasm_bindgen_test]
fn a_table_without_flex_1_or_max_w_cells_is_laid_out_by_the_browser() {
    for direction in ["ltr", "rtl"] {
        let mounted = Mounted::new(Mikui::new().child(two_columns("", "")), direction);
        assert_left_to_the_browser(&mounted);
        let cells = mounted.all("td");
        assert!(width(&cells[1]) > 2.0 * width(&cells[0]), "by content");
        assert_eq!(width(&mounted.one("table")), 600.0);
    }
}

#[wasm_bindgen_test]
fn a_table_with_a_flex_1_or_max_w_cell_keeps_its_column_plan() {
    for class in ["flex-1", "max-w-25"] {
        let mounted = Mounted::new(Mikui::new().child(two_columns(class, "")), "ltr");
        assert_planned(&mounted);
    }
}

#[wasm_bindgen_test]
fn a_table_inside_a_planned_one_is_not_clipped() {
    let inner = two_columns("", "");
    let outer =
        Table::new().row(TableRow::new().cell(TableCell::new().class("flex-1").child(inner)));
    let mounted = Mounted::new(Mikui::new().child(outer), "ltr");
    let cell = mounted.one("table table td");
    assert_eq!(computed(&cell, "overflow"), "visible");
    assert_eq!(
        computed(&mounted.one("table table"), "table-layout"),
        "auto"
    );
}

#[wasm_bindgen_test]
fn a_table_changes_between_the_plan_and_the_browser_without_leftovers() {
    let mounted = Mounted::new(Mikui::new().child(two_columns("", "")), "ltr");
    let cell = first_cell(&mounted.tree.borrow());
    for class in ["flex-1", "", "max-w-25", ""] {
        mounted.tree.borrow_mut().set_class(cell, class).unwrap();
        resize();
        if class.is_empty() {
            assert_left_to_the_browser(&mounted);
        } else {
            assert_planned(&mounted);
        }
    }
}

/// The first cell of the only Table: root, table, section, row, cell.
fn first_cell(tree: &AppTree) -> NodeId {
    (0..4).fold(tree.root(), |id, _| tree.get(id).unwrap().children[0])
}

#[wasm_bindgen_test]
fn a_table_has_the_width_a_browser_gives_it() {
    let table = |parent: &str, class: &str, brother: bool| {
        let mut view = View::new().class(parent);
        if brother {
            view = view.child(View::new().class("w-8 shrink-0"));
        }
        view.child(two_columns("", "").class(class))
    };
    for direction in ["ltr", "rtl"] {
        let widths = |parent: &str, class: &str, brother: bool| {
            let mounted =
                Mounted::new(Mikui::new().child(table(parent, class, brother)), direction);
            width(&mounted.one("table"))
        };
        assert_eq!(widths("flex flex-col items-center", "", false), 600.0);
        assert_eq!(widths("flex", "", true), 568.0);
        let content = widths("flex flex-col items-center", "w-max", false);
        assert!(content > 100.0 && content < 400.0, "{content}");
        assert_eq!(widths("flex", "w-max", true), content);
        // A table that may not shrink keeps all of its parent beside a brother.
        assert_eq!(widths("flex", "shrink-0", true), 600.0);
    }
}

#[wasm_bindgen_test]
fn a_width_class_on_a_table_wins() {
    for (class, want) in [("w-25", 100.0), ("max-w-25", 100.0)] {
        let table = Table::new()
            .class(class)
            .row(TableRow::new().cell(TableCell::text("a")));
        let view = View::new().class("flex flex-col items-center").child(table);
        let mounted = Mounted::new(Mikui::new().child(view), "ltr");
        assert_eq!(width(&mounted.one("table")), want, "{class}");
    }
}

/// A head and a cell in each of two wide columns, with `class` on the parts.
fn sided(table: &str, section_row: &str, head: &str, cell: &str, text: &str) -> Mikui {
    Mikui::new().child(
        Table::new()
            .class(table)
            .header(TableRow::new().cell(TableCell::header().class(head).child(Text::new("Head"))))
            .row(
                TableRow::new().class(section_row).cell(
                    TableCell::new()
                        .class(cell)
                        .child(Text::new("Body").class(text)),
                ),
            ),
    )
}

#[wasm_bindgen_test]
fn a_side_reaches_the_texts_as_in_a_browser() {
    let at = |app: Mikui, direction: &str, selector: &str| {
        let mounted = Mounted::new(app, direction);
        let (left, right) = gaps(&mounted, selector);
        if (left - right).abs() < 2.0 {
            "center"
        } else if left < right {
            "left"
        } else {
            "right"
        }
    };
    for direction in ["ltr", "rtl"] {
        let (start, end) = if direction == "ltr" {
            ("left", "right")
        } else {
            ("right", "left")
        };
        let plain = || sided("", "", "", "", "");
        assert_eq!(at(plain(), direction, "th p"), start);
        assert_eq!(at(plain(), direction, "td p"), start);
        for (class, side) in [
            ("text-left", "left"),
            ("text-right", "right"),
            ("text-center", "center"),
            ("text-start", start),
            ("text-end", end),
        ] {
            assert_eq!(at(sided("", "", class, "", ""), direction, "th p"), side);
            assert_eq!(at(sided("", "", "", class, ""), direction, "td p"), side);
            assert_eq!(at(sided("", class, "", "", ""), direction, "td p"), side);
            assert_eq!(at(sided(class, "", "", "", ""), direction, "td p"), side);
            // A head's own side wins over those further out.
            assert_eq!(at(sided(class, "", "", "", ""), direction, "th p"), start);
        }
        // A text's own side wins over all.
        let own = sided("text-right", "text-right", "", "text-right", "text-left");
        assert_eq!(at(own, direction, "td p"), "left");
    }
}

#[wasm_bindgen_test]
fn a_cell_is_padded_and_has_none_at_the_inline_end_beside_a_checkbox() {
    let row = |class: &str| {
        TableRow::new()
            .cell(TableCell::new().class(class).child(Checkbox::new()))
            .cell(TableCell::text("a").class(class))
    };
    let table = |class: &str, padded: bool| {
        let head = TableRow::new()
            .cell(TableCell::header().child(Checkbox::new()))
            .cell(TableCell::header_text("Head"));
        let body = if padded {
            row(class).padded()
        } else {
            row(class)
        };
        Mikui::new().child(Table::new().header(head).row(body))
    };
    let padding = |el: &Element| {
        ["top", "right", "bottom", "left"].map(|side| computed(el, &format!("padding-{side}")))
    };
    for direction in ["ltr", "rtl"] {
        let rtl = direction == "rtl";
        let checked = |top: &'static str| {
            if rtl {
                [top, "8px", top, "0px"]
            } else {
                [top, "0px", top, "8px"]
            }
        };
        for padded in [false, true] {
            let mounted = Mounted::new(table("", padded), direction);
            let cells = mounted.all("td");
            assert_eq!(padding(&cells[0]), checked("8px"), "padded: {padded}");
            assert_eq!(padding(&cells[1]), ["8px"; 4], "padded: {padded}");
            let heads = mounted.all("th");
            assert_eq!(padding(&heads[0]), checked("0px"));
            assert_eq!(padding(&heads[1]), ["0px", "8px", "0px", "8px"]);
            assert_eq!(heads[1].get_bounding_client_rect().height(), 40.0);
            let mounted = Mounted::new(table("p-4", padded), direction);
            for cell in mounted.all("td") {
                assert_eq!(padding(&cell), ["16px"; 4], "padded: {padded}");
            }
        }
    }
}
