//! Isolated Console Dropdown with one submenu depth. See dropdown/README.md.
#[path = "dropdown/recipe.rs"]
mod recipe;

use crossterm::{
    event::{read, DisableFocusChange, EnableFocusChange, Event},
    execute,
    terminal::size,
};
use mikui_console::ConsoleRenderer;
use recipe::Recipe;
use std::io;

struct Terminal(ConsoleRenderer);
impl Drop for Terminal {
    fn drop(&mut self) {
        // Attempt raw-mode restoration even when reporting/output fails.
        let _ = execute!(io::stdout(), DisableFocusChange);
        let _ = self.0.leave_alt_screen();
    }
}

fn main() -> io::Result<()> {
    // Install the guard before the first fallible terminal operation.
    let terminal = Terminal(ConsoleRenderer::new());
    terminal.0.enter_alt_screen()?;
    execute!(io::stdout(), EnableFocusChange)?;
    let fail = std::env::args().any(|arg| arg == "--fail-after-input");
    let mut recipe = Recipe::new();
    let (columns, rows) = size()?;
    recipe.resize(columns, rows);
    recipe.paint(&mut io::stdout())?;
    loop {
        // Blocking input: there is no animation, timer, worker or idle redraw.
        let event = read()?;
        if fail && matches!(event, Event::Key(_)) {
            return Err(io::Error::other("Dropdown PTY failure control"));
        }
        if recipe.event(event) {
            break;
        }
        recipe.paint(&mut io::stdout())?;
    }
    recipe.close();
    Ok(())
}
