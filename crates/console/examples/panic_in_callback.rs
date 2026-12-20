//! Fixture for a PTY test of a panicking callback
//! (`tests/panic_in_callback_pty.py`).
//!
//! One focused button. Pressing it panics with `mikui-panic-probe`; with
//! `--no-panic` the press does nothing, as a control.

use mikui_console::Mikui;
use mikui_core::components::Button;

fn main() -> std::io::Result<()> {
    let panics = !std::env::args().any(|arg| arg == "--no-panic");
    Mikui::new()?
        .child(Button::new("Trigger").on_press(move || {
            if panics {
                panic!("mikui-panic-probe");
            }
        }))
        .run()
}
