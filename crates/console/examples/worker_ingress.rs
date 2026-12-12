//! Isolated owner adapter for #272. Run `python3 crates/console/examples/worker_ingress/check_pty.py`
//! after building this example; no changes to the production Console event loop.
#[path = "worker_ingress/mod.rs"]
mod worker_ingress;

fn main() -> std::io::Result<()> {
    worker_ingress::run(std::env::args().skip(1).any(|arg| arg == "--no-wake"))
}
