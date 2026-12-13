//! Isolated Console Date Picker. See date_picker/README.md.
#[path = "date_picker/recipe.rs"]
mod recipe;

use crossterm::{
    cursor::Show,
    event::{read, DisableFocusChange, EnableFocusChange, Event},
    execute,
    terminal::{size, EnterAlternateScreen, LeaveAlternateScreen},
};
use mikui_console::ConsoleRenderer;
use recipe::Recipe;
use std::io;

struct Terminal(ConsoleRenderer);
impl Drop for Terminal {
    fn drop(&mut self) {
        // Every restoration is attempted even after a partial entry/I/O error.
        let _ = execute!(io::stdout(), DisableFocusChange);
        let _ = self.0.leave_alt_screen();
        let _ = execute!(io::stdout(), LeaveAlternateScreen);
        let _ = execute!(io::stdout(), Show);
    }
}

fn main() -> io::Result<()> {
    let terminal = Terminal(ConsoleRenderer::new());
    execute!(io::stdout(), EnterAlternateScreen)?;
    terminal.0.enter_alt_screen()?;
    execute!(io::stdout(), EnableFocusChange)?;
    let fail = std::env::args().any(|arg| arg == "--fail-after-input");
    let mut recipe = Recipe::new();
    let (columns, rows) = size()?;
    recipe.resize(columns, rows);
    recipe.paint(&mut io::stdout())?;
    loop {
        // No timer, polling, worker, animation or idle redraw.
        let event = read()?;
        if fail && matches!(event, Event::Key(_)) {
            return Err(io::Error::other("Date Picker PTY failure control"));
        }
        if recipe.event(event) {
            break;
        }
        recipe.paint(&mut io::stdout())?;
    }
    recipe.close();
    Ok(())
}
