use std::io::{self, Write};

use crossterm::{
    cursor::{Hide, MoveTo, Show},
    event::{
        self, DisableMouseCapture, EnableMouseCapture, Event, KeyCode, KeyEventKind, MouseButton,
        MouseEventKind,
    },
    execute, queue,
    style::{style, Print},
    terminal::{self, Clear, ClearType, EnterAlternateScreen, LeaveAlternateScreen},
};
use mikui::{HeadlessNavigationMenu, NavigationItem, NavigationLink};
use mikui_console::{
    renderer::RetainedPresenter, terminal_text::column_width, ConsoleNavigationMenu,
};

const TITLE: &str = "Navigation Menu  (q quits)";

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
        HeadlessNavigationMenu::new(vec![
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
    let mut presenter = std::env::args()
        .any(|arg| arg == "--retained")
        .then(|| RetainedPresenter::new(io::stdout()));
    let (mut width, mut height) = terminal::size()?;
    let mut destination = String::new();
    loop {
        menu.resize(width.saturating_sub(1), height.saturating_sub(2));
        let title = if column_width(TITLE) < usize::from(width) {
            TITLE
        } else {
            ""
        };
        let footer = (height >= 2 && column_width(&destination) < usize::from(width))
            .then_some(destination.as_str());
        if let Some(presenter) = &mut presenter {
            let mut rows = vec![style(title.to_owned())];
            rows.extend(menu.rows().map(style));
            rows.resize(usize::from(height), style(String::new()));
            if let (Some(row), Some(text)) = (rows.last_mut(), footer) {
                *row = style(text.to_owned());
            }
            presenter.present((width, height), &rows)?;
        } else {
            queue!(output, Clear(ClearType::All), MoveTo(0, 0), Print(title))?;
            menu.paint(&mut output, 0, 1)?;
            if let Some(text) = footer {
                queue!(output, MoveTo(0, height - 1), Print(text))?;
            }
            output.flush()?;
        }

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
