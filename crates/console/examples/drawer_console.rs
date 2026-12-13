//! Isolated keyboard Drawer. See drawer_console/README.md.
#[path = "drawer_console/recipe.rs"]
mod recipe;

use crossterm::{
    event::{read, DisableFocusChange, EnableFocusChange, Event},
    execute,
    terminal::{size, EnterAlternateScreen, LeaveAlternateScreen},
};
use mikui_console::ConsoleRenderer;
use mikui_core::overlay::Side;
use recipe::Recipe;
use std::io;

struct Terminal(ConsoleRenderer);
impl Drop for Terminal {
    fn drop(&mut self) {
        let _ = execute!(io::stdout(), DisableFocusChange);
        // Clear/reset inside the alternate screen before restoring its parent.
        let _ = self.0.leave_alt_screen();
        let _ = execute!(io::stdout(), LeaveAlternateScreen);
    }
}

fn main() -> io::Result<()> {
    let args: Vec<_> = std::env::args().collect();
    let side = if args.iter().any(|a| a == "--left") {
        Side::Left
    } else if args.iter().any(|a| a == "--right") {
        Side::Right
    } else if args.iter().any(|a| a == "--top") {
        Side::Top
    } else {
        Side::Bottom
    };
    // Install cleanup before any fallible terminal operation.
    let terminal = Terminal(ConsoleRenderer::new());
    execute!(io::stdout(), EnterAlternateScreen)?;
    terminal.0.enter_alt_screen()?;
    execute!(io::stdout(), EnableFocusChange)?;
    let mut recipe = Recipe::new(side);
    let result = run(&mut recipe, args.iter().any(|a| a == "--fail-after-open"));
    // The local owner can borrow its stack even on an I/O failure.
    recipe.shutdown();
    result
}

fn run(recipe: &mut Recipe, fail: bool) -> io::Result<()> {
    let (columns, rows) = size()?;
    recipe.resize(columns, rows);
    recipe.paint(&mut io::stdout())?;
    loop {
        let event = read()?; // No timer, animation, worker or idle repaint.
        if fail && recipe.drawer.is_open() && matches!(event, Event::Key(_)) {
            return Err(io::Error::other("Drawer Console PTY failure control"));
        }
        if recipe.event(event) {
            return Ok(());
        }
        recipe.paint(&mut io::stdout())?;
    }
}

#[cfg(test)]
#[path = "drawer_console/tests.rs"]
mod tests;
