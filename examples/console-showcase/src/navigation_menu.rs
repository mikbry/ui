use std::io::{self, Write};

use crossterm::{
    cursor::{Hide, MoveTo, Show},
    event::{
        self, DisableMouseCapture, EnableMouseCapture, Event, KeyCode, KeyEventKind, MouseButton,
        MouseEventKind,
    },
    execute, queue,
    style::Print,
    terminal::{self, Clear, ClearType, EnterAlternateScreen, LeaveAlternateScreen},
};
use mikui::{NavigationItem, NavigationLink, NavigationMenu};
use mikui_console::ConsoleNavigationMenu;

struct Terminal;

impl Drop for Terminal {
    fn drop(&mut self) {
        let _ = execute!(
            io::stdout(),
            DisableMouseCapture,
            Show,
            LeaveAlternateScreen
        );
        let _ = terminal::disable_raw_mode();
    }
}

pub(super) fn run() -> io::Result<()> {
    let mut menu = ConsoleNavigationMenu::new(
        NavigationMenu::new(vec![
            NavigationItem::Group {
                label: "Learn".into(),
                links: vec![
                    NavigationLink::new("Overview", "/overview").current(true),
                    NavigationLink::new("Getting started", "/start"),
                ],
            },
            NavigationItem::Group {
                label: "Components".into(),
                links: vec![NavigationLink::new("Sidebar", "/sidebar")],
            },
            NavigationItem::Link(NavigationLink::new("Showcase", "/showcase")),
        ]),
        false,
    );
    if std::env::var_os("HEADLESS").is_some() {
        menu.resize(40, 8);
        let mut output = Vec::new();
        menu.paint(&mut output, 0, 1)?;
        assert!(String::from_utf8_lossy(&output).contains("Learn"));
        return Ok(());
    }

    terminal::enable_raw_mode()?;
    let _terminal = Terminal;
    let mut output = io::stdout();
    execute!(output, EnterAlternateScreen, Hide, EnableMouseCapture)?;
    let (mut width, mut height) = terminal::size()?;
    let mut destination = String::new();
    loop {
        menu.resize(width.saturating_sub(1), height.saturating_sub(2));
        queue!(output, Clear(ClearType::All), MoveTo(0, 0))?;
        if width > 25 {
            queue!(output, Print("Navigation Menu  (q quits)"))?;
        }
        menu.paint(&mut output, 0, 1)?;
        if usize::from(width) > destination.len() && height >= 2 {
            queue!(output, MoveTo(0, height - 1), Print(&destination))?;
        }
        output.flush()?;

        let outcome = match event::read()? {
            Event::Key(key)
                if key.code == KeyCode::Char('q') && key.kind == KeyEventKind::Press =>
            {
                break
            }
            Event::Key(key) => menu.key(key),
            Event::Mouse(mouse) => {
                let point = mouse.row.checked_sub(1).map(|row| (mouse.column, row));
                match mouse.kind {
                    MouseEventKind::Down(MouseButton::Left) => {
                        menu.pointer_down(point);
                        continue;
                    }
                    MouseEventKind::Up(MouseButton::Left) => menu.pointer_up(point),
                    _ => continue,
                }
            }
            Event::Resize(columns, rows) => {
                (width, height) = (columns, rows);
                continue;
            }
            _ => continue,
        };
        if let Some(link) = outcome
            .activate
            .and_then(|target| menu.model().link(target))
        {
            destination = format!("Selected {}", link.label);
        }
    }
    Ok(())
}
