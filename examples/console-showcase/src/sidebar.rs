use std::{cell::Cell, io, io::Write, rc::Rc};

use crossterm::{
    cursor::MoveTo,
    event::{
        self, DisableFocusChange, EnableFocusChange, Event, KeyCode, KeyEventKind, KeyModifiers,
    },
    execute, queue,
    style::Print,
    terminal::{self, Clear, ClearType, EnterAlternateScreen, LeaveAlternateScreen},
};
use mikui_console::prelude::{
    ConsoleRenderer, ConsoleSidebar, HeadlessSidebar, SidebarItem, SidebarSide,
};
use mikui_runtime::NodeId;

struct Terminal(ConsoleRenderer);

impl Drop for Terminal {
    fn drop(&mut self) {
        let _ = execute!(io::stdout(), DisableFocusChange);
        let _ = self.0.leave_alt_screen();
        let _ = execute!(io::stdout(), LeaveAlternateScreen);
    }
}

pub(super) fn run(right: bool) -> io::Result<()> {
    let terminal = Terminal(ConsoleRenderer::new());
    let mut output = io::stdout();
    execute!(output, EnterAlternateScreen)?;
    terminal.0.enter_alt_screen()?;
    execute!(output, EnableFocusChange)?;

    let pages = ["Overview", "Reports", "Settings"];
    let selected = Rc::new(Cell::new(0));
    let active_page = Rc::clone(&selected);
    let items = pages
        .iter()
        .enumerate()
        .map(|(index, label)| SidebarItem {
            id: NodeId::from_raw(index as u32, 0),
            label: (*label).into(),
            disabled: index == 1,
        })
        .collect();
    let side = if right {
        SidebarSide::Right
    } else {
        SidebarSide::Left
    };
    let mut sidebar =
        ConsoleSidebar::new(HeadlessSidebar::new().side(side), items).on_activate(move |id| {
            active_page.set(id.index() as usize);
        });
    let (mut columns, mut rows) = terminal::size()?;
    sidebar.refresh(columns, rows);
    sidebar.focus_edge(false);
    let mut count = 0;

    loop {
        queue!(output, Clear(ClearType::All))?;
        if let Some(area) = sidebar.main_area() {
            let marker = if sidebar.focus().is_none() { ">" } else { " " };
            let title = format!("{marker} {}", pages[selected.get()]);
            let detail = format!("Count {count} (Enter adds one)");
            for (offset, line) in (0..area.height).zip([title.as_str(), detail.as_str()]) {
                print_ascii(
                    &mut output,
                    area.column,
                    area.row + offset,
                    area.width,
                    line,
                )?;
            }
        }
        sidebar.paint(&mut output)?;
        if columns > 1 && rows > 0 {
            print_ascii(
                &mut output,
                0,
                rows - 1,
                columns - 1,
                "Tab/Arrows: focus  Enter: select  Esc: close  Q: quit",
            )?;
        }
        output.flush()?;

        match event::read()? {
            Event::Resize(w, h) => {
                (columns, rows) = (w, h);
                sidebar.refresh(w, h);
            }
            Event::FocusLost => sidebar.blur(),
            Event::FocusGained if sidebar.is_modal() => {
                sidebar.focus_edge(false);
            }
            Event::Key(key) => {
                if key.kind == KeyEventKind::Press
                    && ((key.code == KeyCode::Char('c') && key.modifiers == KeyModifiers::CONTROL)
                        || (key.code == KeyCode::Char('q')
                            && key.modifiers.is_empty()
                            && !sidebar.is_modal()))
                {
                    return Ok(());
                }
                let had_focus = sidebar.focus().is_some();
                if sidebar.key(key).is_consumed() || had_focus || key.kind != KeyEventKind::Press {
                    continue;
                }
                match (key.code, key.modifiers) {
                    (KeyCode::Tab | KeyCode::Down, KeyModifiers::NONE) => {
                        sidebar.focus_edge(false);
                    }
                    (KeyCode::BackTab, KeyModifiers::NONE | KeyModifiers::SHIFT)
                    | (KeyCode::Tab, KeyModifiers::SHIFT)
                    | (KeyCode::Up, KeyModifiers::NONE) => {
                        sidebar.focus_edge(true);
                    }
                    (KeyCode::Enter | KeyCode::Char(' '), KeyModifiers::NONE)
                        if sidebar.main_area().is_some() =>
                    {
                        count += 1
                    }
                    _ => {}
                }
            }
            _ => {}
        }
    }
}

fn print_ascii(
    output: &mut impl Write,
    column: u16,
    row: u16,
    width: u16,
    text: &str,
) -> io::Result<()> {
    queue!(
        output,
        MoveTo(column, row),
        Print(&text[..text.len().min(usize::from(width))])
    )
}
