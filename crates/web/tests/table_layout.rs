#![cfg(target_arch = "wasm32")]
//! What the browser lays out in a Table: its columns, width, sides and padding.

use mikui_core::components::{
    Badge, Button, Checkbox, DropdownMenu, HoverCard, MenuEntry, Mikui, Popover, Select, Table,
    TableCell, TableRow, Text, Tooltip, View,
};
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

/// A head, a body cell and a footer cell, with a class on the table, on every
/// row, on the head, on the other cells and on the texts inside them.
fn weighed(table: &str, row: &str, head: &str, cell: &str, text: &str) -> Table {
    let body = |content: &str| Text::new(content).class(text);
    Table::new()
        .class(table)
        .header(
            TableRow::new()
                .class(row)
                .cell(TableCell::header().class(head).child(Text::new("Head"))),
        )
        .row(
            TableRow::new()
                .class(row)
                .cell(TableCell::new().class(cell).child(body("Body"))),
        )
        .footer_row(
            TableRow::new()
                .class(row)
                .cell(TableCell::new().class(cell).child(body("Foot"))),
        )
}

/// The weights of the head's, the body's and the footer's text.
fn weights(mounted: &Mounted) -> [String; 3] {
    ["th p", "tbody p", "tfoot p"].map(|part| computed(&mounted.one(part), "font-weight"))
}

#[wasm_bindgen_test]
fn a_weight_reaches_the_texts_as_in_a_browser() {
    for direction in ["ltr", "rtl"] {
        let at = |table: Table| {
            let mounted = Mounted::new(Mikui::new().child(table), direction);
            weights(&mounted)
        };
        assert_eq!(at(weighed("", "", "", "", "")), ["500", "400", "500"]);
        for (class, weight) in [
            ("font-normal", "400"),
            ("font-medium", "500"),
            ("font-semibold", "600"),
            ("font-bold", "700"),
        ] {
            // The head's and the footer's own 500 win over one further out.
            assert_eq!(
                at(weighed(class, "", "", "", "")),
                ["500", weight, "500"],
                "table {class}"
            );
            assert_eq!(
                at(weighed("", class, "", "", "")),
                ["500", weight, weight],
                "row {class}"
            );
            assert_eq!(
                at(weighed("", "", class, "", "")),
                [weight, "400", "500"],
                "head {class}"
            );
            assert_eq!(
                at(weighed("", "", "", class, "")),
                ["500", weight, weight],
                "cell {class}"
            );
            // A text's own weight wins over all.
            let own = if class == "font-bold" {
                ("font-normal", "400")
            } else {
                ("font-bold", "700")
            };
            assert_eq!(
                at(weighed(class, class, class, class, own.0)),
                [weight, own.1, own.1],
                "text in {class}"
            );

            // The head's, the body's and the footer's section.
            for section in 0..3 {
                let mounted =
                    Mounted::new(Mikui::new().child(weighed("", "", "", "", "")), direction);
                let id = {
                    let tree = mounted.tree.borrow();
                    let table = tree.get(tree.root()).unwrap().children[0];
                    tree.get(table).unwrap().children[section]
                };
                mounted.tree.borrow_mut().set_class(id, class).unwrap();
                let element = mounted.all("thead, tbody, tfoot").remove(section);
                // `render_tree` does not follow a later class.
                element.set_class_name(class);
                let mut want = ["500", "400", "500"];
                if section > 0 {
                    want[section] = weight;
                }
                assert_eq!(weights(&mounted), want, "section {section} {class}");
            }
        }
    }
}

#[wasm_bindgen_test]
fn a_button_and_a_badge_keep_their_weight_in_a_weighted_cell() {
    let parts = || {
        (
            Button::new("Press"),
            Badge::new("Plain"),
            Badge::new("Nova").nova(),
        )
    };
    let table = |class: &str| {
        let fill = |cell: TableCell| {
            let (button, plain, nova) = parts();
            cell.class(class).child(button).child(plain).child(nova)
        };
        let row = |cell: TableCell| TableRow::new().class(class).cell(fill(cell));
        Table::new()
            .class(class)
            .header(row(TableCell::header()))
            .row(row(TableCell::new()))
            .footer_row(row(TableCell::new()))
    };
    let read = |class: &str| {
        let mounted = Mounted::new(Mikui::new().child(table(class)), "ltr");
        mounted
            .all("button, .badge, .badge-nova")
            .iter()
            .map(|el| computed(el, "font-weight"))
            .collect::<Vec<_>>()
    };
    let own = read("");
    assert_eq!(own.len(), 9);
    // The plain Badge has the weight of its place: head, body, footer.
    assert_eq!([&own[1], &own[4], &own[7]], ["500", "400", "500"]);
    for class in ["font-normal", "font-medium", "font-semibold", "font-bold"] {
        assert_eq!(read(class), own, "{class}");
    }
    // A class on the Badge itself still wins.
    let badge = Badge::new("Own").class("font-bold");
    let row = TableRow::new().cell(TableCell::new().child(badge));
    let mounted = Mounted::new(Mikui::new().child(Table::new().row(row)), "ltr");
    assert_eq!(computed(&mounted.one(".badge"), "font-weight"), "700");
}

fn menu() -> DropdownMenu {
    DropdownMenu::new(Button::new("Open")).entries([MenuEntry::new("Edit")])
}

/// Each overlay with a trigger in a wrapper of its own.
fn overlay(cell: TableCell, kind: &str) -> TableCell {
    match kind {
        "dropdown menu" => cell.child(menu()),
        "popover" => cell.child(Popover::new("Open", "Title")),
        "composed popover" => cell.child(Popover::with_trigger(Button::new("Open"))),
        "tooltip" => cell.child(Tooltip::new("Tip").trigger(Button::new("Open"))),
        "shortcut tooltip" => cell.child(Tooltip::description(Button::new("Open"), "Tip")),
        "hover card" => cell.child(HoverCard::with_trigger(Button::new("Open"))),
        _ => cell.child(Select::new().option("Open")),
    }
}

const OVERLAYS: [&str; 7] = [
    "dropdown menu",
    "popover",
    "composed popover",
    "tooltip",
    "shortcut tooltip",
    "hover card",
    "select",
];

/// The space left and right of the first button inside `outer`.
fn room(mounted: &Mounted, outer: &str) -> (f64, f64) {
    let outer = mounted.one(outer);
    let inner = outer.query_selector("button").unwrap().expect("a trigger");
    let (outer, inner) = (
        outer.get_bounding_client_rect(),
        inner.get_bounding_client_rect(),
    );
    (inner.left() - outer.left(), outer.right() - inner.right())
}

#[wasm_bindgen_test]
fn a_trigger_follows_the_side_of_its_cell() {
    let mut wrong = Vec::new();
    for kind in OVERLAYS {
        for direction in ["ltr", "rtl"] {
            for class in ["", "text-right", "text-center", "text-left"] {
                let row = TableRow::new().cell(overlay(TableCell::new().class(class), kind));
                let mounted = Mounted::new(Mikui::new().child(Table::new().row(row)), direction);
                let (left, right) = room(&mounted, "td");
                // The cell's padding is 8px on each side.
                // A Select's trigger is a block of its own width, as the
                // reference's is: it stays at the start.
                let side = if kind == "select" { "" } else { class };
                let follows = match side {
                    "text-center" => (left - right).abs() < 1.0 && left > 100.0,
                    "text-right" => (right - 8.0).abs() < 1.0,
                    "text-left" => (left - 8.0).abs() < 1.0,
                    _ if direction == "ltr" => (left - 8.0).abs() < 1.0,
                    _ => (right - 8.0).abs() < 1.0,
                };
                if !follows {
                    wrong.push(format!("{kind} {direction} {class:?}: {left} | {right}"));
                }
            }
        }
    }
    assert!(wrong.is_empty(), "{wrong:#?}");
}

#[wasm_bindgen_test]
fn a_menu_outside_a_table_stays_where_it_was() {
    for direction in ["ltr", "rtl"] {
        let view = View::new().class("plain").child(menu());
        let mounted = Mounted::new(Mikui::new().child(view), direction);
        let (left, right) = room(&mounted, ".plain");
        assert!((left - right).abs() < 1.0 && left > 100.0, "{left} {right}");
        let trigger = mounted.one("[data-slot=dropdown-menu-trigger]");
        let wrapper = trigger.parent_element().unwrap();
        assert_eq!(computed(&wrapper, "display"), "flex");
    }
}

#[wasm_bindgen_test]
fn a_checkbox_does_not_raise_its_row() {
    let table = |checkbox: bool| {
        let first = |head: bool| {
            let cell = if head {
                TableCell::header()
            } else {
                TableCell::new()
            };
            if checkbox {
                cell.child(Checkbox::new().nova())
            } else {
                cell.child(Text::new("x"))
            }
        };
        let row = || {
            TableRow::new()
                .cell(first(false))
                .cell(TableCell::text("name"))
        };
        Table::new()
            .header(
                TableRow::new()
                    .cell(first(true))
                    .cell(TableCell::header_text("Name")),
            )
            .row(row())
            .row(row())
            .row(row())
    };
    for direction in ["ltr", "rtl"] {
        let heights = |checkbox: bool| {
            let mounted = Mounted::new(Mikui::new().child(table(checkbox)), direction);
            mounted
                .all("tr, table")
                .iter()
                .map(|el| el.get_bounding_client_rect().height())
                .collect::<Vec<_>>()
        };
        assert_eq!(heights(true), heights(false), "{direction}");
        // The box stays in the middle of its row's text, whatever the font.
        let mounted = Mounted::new(Mikui::new().child(table(true)), direction);
        mounted
            .host
            .set_attribute("style", "width: 600px; font-family: Arial")
            .unwrap();
        let middle = |selector: &str| {
            let rect = mounted.one(selector).get_bounding_client_rect();
            rect.top() + rect.height() / 2.0
        };
        let off = middle("td .checkbox") - middle("td p");
        assert!(off.abs() < 0.6, "{off}");
    }
}

#[wasm_bindgen_test]
fn a_row_that_holds_an_open_trigger_has_the_open_ground() {
    let table = Table::new().row(TableRow::new().cell(TableCell::new().child(Button::new("Menu"))));
    let mounted = Mounted::new(Mikui::new().child(table), "ltr");
    let row = mounted.one("tr");
    row.set_attribute("style", "transition: none").unwrap();
    let closed = computed(&row, "background-color");
    let button = mounted.one("button");
    button.set_attribute("aria-expanded", "true").unwrap();
    let open = computed(&row, "background-color");
    assert_ne!(open, closed);
    button.set_attribute("aria-expanded", "false").unwrap();
    assert_eq!(computed(&row, "background-color"), closed);
}
