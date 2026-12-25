//! The live table of ADR 0026, fed by a thread. Run it as `live_table` says.

include!("../tests/adr_programs/live_table.rs");

/// Stands for a feed: new prices every tenth of a second.
fn read_quotes(timeout: Duration) -> Option<Vec<Quote>> {
    static TICK: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
    std::thread::sleep(timeout.min(Duration::from_millis(100)));
    let tick = TICK.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let quotes = ["ACME", "GLOBEX", "INITECH"].iter().zip(1..);
    let quotes = quotes.map(|(symbol, id)| Quote {
        id,
        symbol: (*symbol).into(),
        price: f64::from(100 * id as u32 + tick % 10),
    });
    Some(quotes.collect())
}
