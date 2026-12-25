//! A table of 300 rows that a thread updates ten times a second, with a field
//! that filters it: a start for an application with live data.
//!
//! - Linux and Windows:
//!   `cargo run --release -p mikui --example live_table --features wgpu`
//! - macOS, where the default window does not run views yet:
//!   `MIKUI_APPKIT=winit cargo run --release -p mikui --example live_table
//!   --no-default-features --features wgpu,macos-winit,slug`

use mikui::prelude::*;
use std::thread;
use std::time::Duration;

pub struct Record {
    pub id: u64,
    pub name: String,
    pub price: u64,
    pub updates: u64,
}

pub fn records() -> Vec<Record> {
    let record = |id| Record {
        id,
        name: format!("Item {id:03}"),
        price: 100 + id,
        updates: 0,
    };
    (0..300).map(record).collect()
}

/// Stands for what a feed would bring.
pub fn change(records: &mut Vec<Record>) {
    for record in records {
        record.price += (record.id + record.updates) % 3;
        record.updates += 1;
    }
}

pub fn table_view(cx: Cx, records: State<Vec<Record>>) -> impl Component {
    let filter = cx.state(String::new);
    let wanted = filter.read(|filter| filter.to_lowercase());
    let table = records.read(|records| {
        let shown = records
            .iter()
            .filter(|record| record.name.to_lowercase().contains(&wanted));
        let header = TableRow::new()
            .cell(TableCell::header_text("Name"))
            .cell(TableCell::header_text("Price"))
            .cell(TableCell::header_text("Updates"))
            .cell(TableCell::header_text("Id"));
        Table::new().header(header).rows(
            cx,
            shown,
            |record| record.id,
            |_, record| {
                TableRow::new()
                    .cell(TableCell::text(record.name.clone()))
                    .cell(TableCell::text(record.price.to_string()))
                    .cell(TableCell::text(record.updates.to_string()))
                    .cell(TableCell::text(record.id.to_string()))
            },
        )
    });
    let field = TextField::new("")
        .placeholder("Filter by name")
        .accessible_name("Filter")
        .on_change(move |text| filter.set(text));
    View::new()
        .class("flex-1 gap-4 p-4")
        .child(field)
        .child(ScrollArea::new().class("flex-1 h-0").child(table))
}

fn main() -> Result<(), MikuiError> {
    let app = Application::new()?;
    let state = app.state(records());
    let feed = state.remote();
    thread::spawn(move || {
        while !feed.is_closed() {
            thread::sleep(Duration::from_millis(100));
            // Fails when the window is closed, or too far behind to take more.
            let _ = feed.update(change);
        }
    });
    let window = Window::new()
        .title("Live table")
        .view(move |cx| table_view(cx, state));
    app.window(window).run()
}
