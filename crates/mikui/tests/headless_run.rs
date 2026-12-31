//! [`Application::run`] of the Graphics renderer goes through the core's loop,
//! which runs views, in every window it has. `HEADLESS` keeps the test off the
//! window system. One test, as it sets the environment.

#![cfg(all(
    mikui_renderer = "graphics",
    any(target_os = "windows", target_os = "linux", target_os = "macos")
))]

use std::cell::Cell;
use std::rc::Rc;

use mikui::prelude::Text;
use mikui::{Application, Window};

/// The first program of ADR 0026, which the other renderers refuse.
mod counter {
    include!("adr_programs/counter.rs");

    pub fn run() -> Result<(), MikuiError> {
        main()
    }
}

#[test]
fn a_view_runs_headless() {
    std::env::set_var("HEADLESS", "1");
    // No window opens, so it does not matter which one is asked for.
    std::env::set_var("MIKUI_APPKIT", "winit");
    let runs = Rc::new(Cell::new(0));
    let ran = Rc::clone(&runs);
    Application::new()
        .expect("renderer")
        .window(Window::new().view(move |_| {
            ran.set(ran.get() + 1);
            Text::new("hello")
        }))
        .run()
        .expect("run");
    assert_eq!(runs.get(), 1);

    counter::run().expect("the counter of the ADR runs");
}
