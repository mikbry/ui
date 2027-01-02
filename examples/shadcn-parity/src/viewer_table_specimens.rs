//! Every combination of the Table's rows and cells for `measured/`, and one
//! Table that the positions script sizes. They are not examples: no viewer
//! list names them.
use mikui_core::components::{
    Button, ButtonIconPosition, ButtonSize, Checkbox, Collapsible, CollapsibleContent,
    CollapsibleTrigger, Component, LowerToTree, LoweringRegistry, Table, TableCaption, TableCell,
    TableRow, Text, View,
};
#[cfg(feature = "webgpu-canvas")]
use mikui_core::components::{Separator, SeparatorOrientation};
use mikui_core::headless::ButtonVariant;
use mikui_core::layout::Direction;
use mikui_runtime::{AppTree, ClassParseError, NodeId, TableCellKind, TableSectionKind};

const FLAGS: [bool; 2] = [false, true];
const SECTIONS: [TableSectionKind; 3] = [
    TableSectionKind::Header,
    TableSectionKind::Body,
    TableSectionKind::Footer,
];

#[derive(Clone, Copy)]
struct RowSpecimen {
    section: TableSectionKind,
    last: bool,
    selected: bool,
    open: bool,
}

/// The same order as the reference's page.
fn row_specimens() -> impl Iterator<Item = RowSpecimen> {
    SECTIONS.into_iter().flat_map(|section| {
        (0..8).map(move |index| RowSpecimen {
            section,
            last: FLAGS[index >> 2 & 1],
            selected: FLAGS[index >> 1 & 1],
            open: FLAGS[index & 1],
        })
    })
}

fn cell_specimens() -> impl Iterator<Item = (TableSectionKind, bool)> {
    [TableSectionKind::Body, TableSectionKind::Footer]
        .into_iter()
        .flat_map(|section| FLAGS.map(|checkbox| (section, checkbox)))
}

/// Two rows in one section. [`Table`] has one header and one footer row, so the
/// section is built on the tree.
pub(super) struct Rows(RowSpecimen);

impl Component for Rows {}

impl LowerToTree for Rows {
    fn lower_to_tree(
        &mut self,
        tree: &mut AppTree,
        parent: NodeId,
        registry: &LoweringRegistry,
    ) -> Result<NodeId, ClassParseError> {
        let one = self.0;
        let kind = if one.section == TableSectionKind::Header {
            TableCellKind::ColumnHeader
        } else {
            TableCellKind::Data
        };
        let table = tree.push_table(parent, "")?;
        let section = tree.push_table_section(table, one.section, "")?;
        for end in FLAGS {
            let row = tree.push_table_row(section, "")?;
            let measured = end == one.last;
            // A row is selected by its checkbox, as a user selects it.
            let first: Box<dyn LowerToTree> = if measured && one.selected {
                Box::new(
                    Checkbox::new()
                        .nova()
                        .default_checked(true)
                        .select_table_row()
                        .accessible_name("One"),
                )
            } else {
                Box::new(Text::new("One"))
            };
            let last: Box<dyn LowerToTree> = if measured && one.open {
                Box::new(open())
            } else {
                Box::new(Text::new("Two"))
            };
            let middle: Box<dyn LowerToTree> = Box::new(Text::new("A cell of text in the middle"));
            for child in [first, middle, last] {
                let cell = tree.push_table_cell(row, kind, "")?;
                let mut child = child;
                child.lower_to_tree(tree, cell, registry)?;
            }
        }
        Ok(table)
    }
}

/// A button that says it is expanded, as high as the text beside it.
fn open() -> Collapsible {
    let button = Button::new("Open")
        .variant(ButtonVariant::Link)
        .class("h-5 p-0");
    let parts = View::new()
        .child(CollapsibleTrigger::new(button))
        .child(CollapsibleContent::new());
    Collapsible::composed(parts).default_open(true)
}

#[cfg(target_arch = "wasm32")]
fn query(name: &str) -> Option<String> {
    super::viewer_button_specimens::query(name)
}

#[cfg(not(target_arch = "wasm32"))]
fn query(_: &str) -> Option<String> {
    None
}

fn directed(view: View) -> View {
    let right_to_left = query("lang").is_some_and(|lang| lang != "en");
    view.direction(if right_to_left {
        Direction::Rtl
    } else {
        Direction::Ltr
    })
}

fn cell_table(checkbox: bool) -> Table {
    let content = |cell: TableCell, text: &str| {
        if checkbox {
            cell.child(Checkbox::new().nova().accessible_name(text))
        } else {
            cell.child(Text::new(text))
        }
    };
    let row = |first: TableCell, other: TableCell| TableRow::new().cell(first).cell(other);
    Table::new()
        .caption("Caption")
        .header(row(
            content(TableCell::header(), "Head"),
            TableCell::header_text("Other"),
        ))
        .row(row(
            content(TableCell::new(), "Body"),
            TableCell::text("Other"),
        ))
        .footer_row(row(
            content(TableCell::new(), "Footer"),
            TableCell::text("Other"),
        ))
}

/// What `mount` writes on a wrapper in the DOM pane, as classes for the canvas,
/// around `child`.
fn wrapper(width: f32, child: impl LowerToTree + 'static) -> View {
    #[cfg(feature = "webgpu-canvas")]
    {
        // Tailwind's spacing step is 4px: two Separators, 1px each, take the
        // rest of a width such as 766.
        let pixels = width as u32;
        let column = View::new().class(format!("flex flex-col w-{}", pixels / 4));
        if pixels % 4 == 0 {
            return column.child(child);
        }
        let line = || Separator::new().orientation(SeparatorOrientation::Vertical);
        View::new()
            .class(format!("flex flex-row w-{}", pixels.div_ceil(4)))
            .child(View::new().class("flex flex-col flex-1").child(child))
            .child(line())
            .child(line())
    }
    #[cfg(not(feature = "webgpu-canvas"))]
    {
        let _ = width;
        View::new().child(child)
    }
}

pub(super) fn examples() -> View {
    let shown = query("show");
    let is = |name: &str| shown.as_deref().is_none_or(|asked| asked == name);
    let mut grid = View::new();
    for one in row_specimens() {
        let name = match one.section {
            TableSectionKind::Header => "header",
            TableSectionKind::Footer => "footer",
            _ => "body",
        };
        if is(name) {
            grid = grid.child(wrapper(400.0, Rows(one)));
        }
    }
    for (_, checkbox) in cell_specimens() {
        if is("cells") {
            grid = grid.child(wrapper(400.0, cell_table(checkbox)));
        }
    }
    #[cfg(feature = "webgpu-canvas")]
    let grid = grid.class("flex flex-wrap items-start gap-12 p-12");
    directed(grid)
}

// The placed tables.

#[derive(Default)]
struct Placed {
    caption: Option<&'static str>,
    head: Vec<Cell>,
    body: Vec<Vec<Cell>>,
    foot: Option<Vec<Cell>>,
    wrap: bool,
}

#[derive(Clone, Copy, Default)]
struct Cell {
    text: &'static str,
    checkbox: bool,
    menu: bool,
    class: &'static str,
    span: u16,
}

fn word(text: &'static str) -> Cell {
    Cell {
        text,
        ..Cell::default()
    }
}

fn words(texts: &[&'static str]) -> Vec<Cell> {
    texts.iter().map(|text| word(text)).collect()
}

fn classed(text: &'static str, class: &'static str) -> Cell {
    Cell {
        class,
        ..word(text)
    }
}

const CHECK: Cell = Cell {
    text: "",
    checkbox: true,
    menu: false,
    class: "",
    span: 0,
};

fn content(kind: &str) -> Placed {
    match kind {
        "actions" => Placed {
            head: vec![
                word("Product"),
                word("Price"),
                classed("Actions", "text-right"),
            ],
            body: [
                ["Wireless Mouse", "$29.99"],
                ["Mechanical Keyboard", "$129.99"],
                ["USB-C Hub", "$49.99"],
            ]
            .into_iter()
            .map(|[name, price]| {
                let menu = Cell {
                    menu: true,
                    ..classed("", "text-right")
                };
                vec![classed(name, "font-medium"), word(price), menu]
            })
            .collect(),
            ..Placed::default()
        },
        "plain" => Placed {
            head: words(&["Name", "Price", "Updates", "Id"]),
            body: vec![
                words(&["Item 001", "101", "0", "1"]),
                words(&["Item 002", "102", "1", "2"]),
                words(&["Item 003", "103", "2", "3"]),
                words(&["Item 004", "104", "3", "4"]),
            ],
            ..Placed::default()
        },
        "check" => Placed {
            head: [vec![CHECK], words(&["Name", "Email", "Role"])].concat(),
            body: vec![
                [vec![CHECK], words(&["Ada", "ada@example.com", "Owner"])].concat(),
                [vec![CHECK], words(&["Grace", "grace@example.com", "Member"])].concat(),
            ],
            ..Placed::default()
        },
        "fixed" => Placed {
            head: vec![
                classed("One", "w-20"),
                classed("Two", "w-30"),
                classed("Three", "w-50"),
            ],
            body: vec![words(&["a", "b", "c"]), words(&["d", "e", "f"])],
            ..Placed::default()
        },
        "two" => Placed {
            head: vec![
                classed("Code", "w-15"),
                word("Name"),
                classed("Price", "w-35"),
                word("Status"),
            ],
            body: vec![
                words(&["A1", "Wireless Mouse", "$29.99", "In stock"]),
                words(&["B2", "USB-C Hub", "$49.99", "Sold"]),
            ],
            ..Placed::default()
        },
        "wrap" => Placed {
            wrap: true,
            head: words(&["Description", "Summary", "Id"]),
            body: vec![words(&[
                "The quick brown fox jumps over the lazy dog and then keeps running across the wide green field until sunset.",
                "A short note of six words.",
                "42",
            ])],
            ..Placed::default()
        },
        "span" => Placed {
            head: words(&["Name", "Price", "Stock"]),
            body: vec![
                words(&["Pen", "$2", "12"]),
                words(&["Ink", "$5", "7"]),
                vec![
                    Cell {
                        span: 2,
                        ..word("A total line that is much wider than the two columns above it")
                    },
                    word("19"),
                ],
            ],
            ..Placed::default()
        },
        _ => demo(),
    }
}

fn demo() -> Placed {
    let invoices = [
        ["INV001", "Paid", "Credit Card", "$250.00"],
        ["INV002", "Pending", "PayPal", "$150.00"],
        ["INV003", "Unpaid", "Bank Transfer", "$350.00"],
        ["INV004", "Paid", "Credit Card", "$450.00"],
        ["INV005", "Paid", "PayPal", "$550.00"],
        ["INV006", "Pending", "Bank Transfer", "$200.00"],
        ["INV007", "Unpaid", "Credit Card", "$300.00"],
    ];
    Placed {
        caption: Some("A list of your recent invoices."),
        head: vec![
            classed("Invoice", "w-25"),
            word("Status"),
            word("Method"),
            classed("Amount", "text-right"),
        ],
        body: invoices
            .into_iter()
            .map(|[id, status, method, amount]| {
                vec![
                    classed(id, "font-medium"),
                    word(status),
                    word(method),
                    classed(amount, "text-right"),
                ]
            })
            .collect(),
        foot: Some(vec![
            Cell {
                span: 3,
                ..word("Total")
            },
            classed("$2,500.00", "text-right"),
        ]),
        wrap: false,
    }
}

fn menu() -> Button {
    // Icon "ellipsis": Lucide, ISC.
    const ELLIPSIS: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><circle cx="12" cy="12" r="1"/><circle cx="19" cy="12" r="1"/><circle cx="5" cy="12" r="1"/></svg>"#;
    Button::new("")
        .variant(ButtonVariant::Ghost)
        .size(ButtonSize::Icon)
        .class("size-8")
        .accessible_name("Open menu")
        .icon(
            ButtonIconPosition::Start,
            mikui_svg::parse_svg(ELLIPSIS).expect("a valid icon"),
        )
}

fn placed_row(header: bool, cells: &[Cell], wrap: bool) -> TableRow {
    cells.iter().fold(TableRow::new(), |row, one| {
        let mut cell = if header {
            TableCell::header()
        } else {
            TableCell::new()
        };
        let mut class = one.class.to_owned();
        if wrap {
            class.push_str(" whitespace-normal");
        }
        cell = cell.class(class.trim()).col_span(one.span);
        if one.checkbox {
            cell = cell.child(Checkbox::new().nova().accessible_name("Select"));
        }
        if one.menu {
            cell = cell.child(menu());
        }
        if !one.text.is_empty() {
            // On a line, as the reference's span is.
            cell = cell.child(Text::new(one.text).class("inline"));
        }
        row.cell(cell)
    })
}

pub(super) fn placed_example() -> View {
    let placed = content(query("kind").as_deref().unwrap_or("demo"));
    let wrap = placed.wrap;
    let mut table = Table::new().header(placed_row(true, &placed.head, wrap));
    for cells in &placed.body {
        table = table.row(placed_row(false, cells, wrap));
    }
    if let Some(cells) = &placed.foot {
        table = table.footer_row(placed_row(false, cells, wrap));
    }
    if let Some(caption) = placed.caption {
        table = table.caption(TableCaption::text(caption));
    }
    let width = query("width")
        .and_then(|value| value.parse().ok())
        .unwrap_or(480.0);
    let around = View::new().child(wrapper(width, table));
    // Where the DOM pane's fixed box is.
    #[cfg(feature = "webgpu-canvas")]
    let around = around.class("p-10");
    directed(around)
}

/// Names the specimens' wrappers and measured parts as the reference does, or
/// places the one Table.
#[cfg(all(target_arch = "wasm32", not(feature = "webgpu-canvas")))]
pub(super) fn mount(placed: bool) -> Result<(), wasm_bindgen::JsValue> {
    use wasm_bindgen::{JsCast, JsValue};
    let Some(document) = web_sys::window().and_then(|window| window.document()) else {
        return Ok(());
    };
    let missing = || JsValue::from_str("Table specimen missing");
    let tables = document.query_selector_all("table.table")?;
    let table = |index: u32| {
        tables
            .item(index)
            .and_then(|node| node.dyn_into::<web_sys::Element>().ok())
            .ok_or_else(missing)
    };
    if placed {
        let wrapper = table(0)?.parent_element().ok_or_else(missing)?;
        let width = query("width").unwrap_or_else(|| "480".to_owned());
        wrapper.set_attribute("data-placed", "")?;
        return wrapper.set_attribute(
            "style",
            &format!("position:fixed;top:40px;left:40px;width:{width}px"),
        );
    }
    if tables.length() as usize != row_specimens().count() + cell_specimens().count() {
        return Err(missing());
    }
    let section = |kind: TableSectionKind| match kind {
        TableSectionKind::Header => "header",
        TableSectionKind::Footer => "footer",
        _ => "body",
    };
    let mut index = 0;
    let mut grid = None;
    let mut name = |attributes: &[(&str, &str)], measured: String| {
        let table = table(index)?;
        index += 1;
        let wrapper = table.parent_element().ok_or_else(missing)?;
        wrapper.set_attribute("style", "width:400px")?;
        for (name, value) in attributes {
            wrapper.set_attribute(name, value)?;
        }
        table
            .query_selector(&measured)?
            .ok_or_else(missing)?
            .set_attribute("data-measured", "")?;
        grid = wrapper.parent_element();
        Ok::<_, JsValue>(())
    };
    for one in row_specimens() {
        name(
            &[
                ("data-specimen-section", section(one.section)),
                ("data-specimen-last", &one.last.to_string()),
                ("data-specimen-selected", &one.selected.to_string()),
                ("data-specimen-open", &one.open.to_string()),
            ],
            format!("tr:nth-child({})", 1 + usize::from(one.last)),
        )?;
    }
    for (kind, checkbox) in cell_specimens() {
        let at = if kind == TableSectionKind::Footer {
            "tfoot td"
        } else {
            "tbody td"
        };
        name(
            &[
                ("data-specimen-cell", section(kind)),
                ("data-specimen-checkbox", &checkbox.to_string()),
            ],
            at.to_owned(),
        )?;
    }
    // The head is measured on every cell specimen.
    for index in row_specimens().count()..tables.length() as usize {
        table(index as u32)?
            .query_selector("th")?
            .ok_or_else(missing)?
            .set_attribute("data-measured", "")?;
    }
    grid.ok_or_else(missing)?.set_attribute(
        "style",
        "display:flex;flex-wrap:wrap;align-items:flex-start;gap:48px;padding:48px",
    )
}
