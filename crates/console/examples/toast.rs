//! Isolated caller-owned Console Toast recipe. See toast/README.md.
#[path = "toast/recipe.rs"]
mod recipe;

use crossterm::{
    event::{poll, read, DisableFocusChange, EnableFocusChange, Event},
    execute,
    terminal::size,
};
use mikui_console::ConsoleRenderer;
use recipe::Recipe;
use std::{io, time::Instant};

struct Terminal(ConsoleRenderer);
impl Drop for Terminal {
    fn drop(&mut self) {
        let _ = execute!(io::stdout(), DisableFocusChange);
        let _ = self.0.leave_alt_screen();
    }
}

fn main() -> io::Result<()> {
    // Install before any fallible terminal operation, as in the Dropdown owner.
    let terminal = Terminal(ConsoleRenderer::new());
    terminal.0.enter_alt_screen()?;
    execute!(io::stdout(), EnableFocusChange)?;
    let fail = std::env::args().any(|arg| arg == "--fail-after-input");
    let mut recipe = Recipe::new();
    let (columns, rows) = size()?;
    recipe.resize(columns, rows);
    recipe.paint(&mut io::stdout())?;
    loop {
        // Only a real host deadline needs polling. Persistent/empty stacks
        // block on input, with no idle tick, redraw, worker or animation.
        let event = match recipe.next_deadline() {
            Some(deadline) if !poll(deadline.saturating_duration_since(Instant::now()))? => None,
            _ => Some(read()?),
        };
        let now = Instant::now();
        let expired = recipe.expire(now);
        if let Some(event) = event {
            if fail && matches!(event, Event::Key(_)) {
                return Err(io::Error::other("Toast PTY failure control"));
            }
            if recipe.event(event, now) {
                break;
            }
        } else if !expired {
            continue;
        }
        recipe.paint(&mut io::stdout())?;
    }
    Ok(())
}
