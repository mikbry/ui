//! Fixture for a PTY test of a panicking callback
//! (`tests/panic_in_callback_pty.py`).
//!
//! One focused button. Pressing it panics with `mikui-panic-probe`. Flags:
//!
//! - `--no-panic`: the press does nothing, as a control.
//! - `--caught`: the callback catches its panic and the session goes on.
//! - `--mouse`: also mount a Popover, which turns mouse capture on.
//! - `--retained`: run with retained terminal rows.
//! - `--app-hook`: set a panic hook of the application's own first; after a
//!   normal exit, panic once more to show that hook is the one in place.

use mikui_console::Mikui;
use mikui_core::components::{Button, Popover};

fn main() -> std::io::Result<()> {
    let flag = |name: &str| std::env::args().any(|arg| arg == name);
    let (panics, caught) = (!flag("--no-panic"), flag("--caught"));
    let app_hook = flag("--app-hook");
    if app_hook {
        let default = std::panic::take_hook();
        std::panic::set_hook(Box::new(move |info| {
            eprintln!("application-hook");
            default(info);
        }));
    }
    let mut app = Mikui::new()?.child(Button::new("Trigger").on_press(move || {
        if caught {
            let _ = std::panic::catch_unwind(|| panic!("mikui-panic-probe"));
        } else if panics {
            panic!("mikui-panic-probe");
        }
    }));
    if flag("--mouse") {
        app = app.child(Popover::new("More", "Details"));
    }
    if flag("--retained") {
        app.run_retained()?;
    } else {
        app.run()?;
    }
    if app_hook {
        panic!("after-run");
    }
    Ok(())
}
