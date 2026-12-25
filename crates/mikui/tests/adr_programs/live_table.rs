// `read_quotes` waits for the next snapshot and
// returns `None` after the given time without one.
use mikui::prelude::*;
use std::time::Duration;

struct Quote {
    id: u64,
    symbol: String,
    price: f64,
}

fn quotes_table(cx: Cx, quotes: State<Vec<Quote>>) -> impl Component {
    quotes.read(|quotes| {
        // The records, their key, and a builder for one row with the row's
        // own `Cx`.
        Table::new().rows(cx, quotes, |quote| quote.id, |_row, quote| {
            TableRow::new()
                .cell(TableCell::text(quote.symbol.clone()))
                .cell(TableCell::text(format!("{:.2}", quote.price)))
        })
    })
}

fn main() -> Result<(), MikuiError> {
    let app = Application::new()?;
    let quotes = app.state(Vec::new());
    let feed = quotes.remote();
    std::thread::spawn(move || {
        while !feed.is_closed() {
            if let Some(snapshot) = read_quotes(Duration::from_millis(500)) {
                let _ = feed.set(snapshot); // fails only when closed
            }
        }
    });
    app.window(Window::new().title("Quotes").view(move |cx| quotes_table(cx, quotes)))
        .run()
}
