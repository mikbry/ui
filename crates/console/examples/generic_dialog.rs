//! Standalone keyboard-only generic Dialog. See generic_dialog/README.md.
#[path = "generic_dialog/recipe.rs"]
mod recipe;

#[cfg(test)]
#[path = "generic_dialog/tests.rs"]
mod tests;

use crossterm::{
    cursor::MoveTo,
    event::{read, DisableFocusChange, EnableFocusChange, Event},
    execute,
    style::Print,
    terminal::size,
};
use mikui_console::ConsoleRenderer;
use recipe::Recipe;
use std::io;

struct Session {
    recipe: Recipe,
    terminal: ConsoleRenderer,
}
impl Drop for Session {
    fn drop(&mut self) {
        // State/stack cleanup and Unmount notifications precede terminal cleanup
        // on normal return, read/write errors and Rust unwinding alike.
        let count = self.recipe.shutdown();
        let _ = execute!(
            io::stdout(),
            MoveTo(0, 0),
            Print(format!("Shutdown Unmount:{count} Owned:0"))
        );
        let _ = execute!(io::stdout(), DisableFocusChange);
        let _ = self.terminal.leave_alt_screen();
    }
}

fn main() -> io::Result<()> {
    let mut session = Session {
        recipe: Recipe::new(),
        terminal: ConsoleRenderer::new(),
    };
    session.terminal.enter_alt_screen()?;
    execute!(io::stdout(), EnableFocusChange)?;
    let fail = std::env::args().any(|a| a == "--fail-after-input");
    let panic = std::env::args().any(|a| a == "--panic-after-input");
    let (columns, rows) = size()?;
    session.recipe.resize(columns, rows);
    session.recipe.paint(&mut io::stdout())?;
    loop {
        let event = read()?;
        // Failure controls wait until a real key opened the Dialog, proving
        // cleanup of an active life rather than only a closed terminal owner.
        if matches!(event, Event::Key(_)) && session.recipe.is_open() {
            assert!(!panic, "Generic Dialog PTY panic control");
            if fail {
                return Err(io::Error::other("Generic Dialog PTY failure control"));
            }
        }
        if session.recipe.event(event) {
            break;
        }
        session.recipe.paint(&mut io::stdout())?;
    }
    Ok(())
}
