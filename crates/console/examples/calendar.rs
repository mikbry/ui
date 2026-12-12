//! Real crossterm event loop with RAII terminal restoration.
use crossterm::{
    cursor::Show,
    event::{self, Event, KeyCode},
    execute,
    terminal::{self, EnterAlternateScreen, LeaveAlternateScreen},
};
use mikui_console::{CalendarFocus, ConsoleCalendar};
use mikui_core::headless::{Calendar, CalendarDate, CalendarRange};
use std::io;
struct Terminal;
impl Terminal {
    fn enter() -> io::Result<Self> {
        terminal::enable_raw_mode()?;
        let guard = Self;
        execute!(io::stdout(), EnterAlternateScreen)?;
        Ok(guard)
    }
}
impl Drop for Terminal {
    fn drop(&mut self) {
        let _ = execute!(io::stdout(), Show, LeaveAlternateScreen);
        let _ = terminal::disable_raw_mode();
    }
}
fn main() -> io::Result<()> {
    let _terminal = Terminal::enter()?;
    let mut projection = ConsoleCalendar::new(Calendar::new(
        CalendarDate::new(2024, 1, 31).unwrap(),
        CalendarRange::new(
            CalendarDate::new(2024, 1, 15).unwrap(),
            CalendarDate::new(2024, 3, 3).unwrap(),
        )
        .unwrap(),
    ));
    let (width, height) = terminal::size()?;
    projection.refresh(width, height);
    projection.set_focus(Some(CalendarFocus::Day));
    loop {
        projection.paint(&mut io::stdout())?;
        match event::read()? {
            Event::Resize(w, h) => {
                projection.refresh(w, h);
            }
            Event::Key(key) if key.code == KeyCode::Char('q') => break,
            Event::Key(key) => {
                projection.key(key);
            }
            _ => {}
        }
    }
    Ok(())
}
