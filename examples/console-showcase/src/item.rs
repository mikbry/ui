use std::{cell::RefCell, io, rc::Rc};

use crossterm::{
    event::{self, Event, KeyCode, KeyEventKind},
    style::{StyledContent, Stylize},
};
use mikui::Button;
use mikui_console::{
    components::{walk_tree_with_width, ScrollWindow, Selectable},
    renderer::RetainedPresenter,
    ConsoleApp, ConsoleRenderer, Line,
};
use showcase_common::item::{items, CoreMikui, READY};

pub(super) fn launcher() -> Button {
    Button::new("Item").on_press(|| {
        if let Err(error) = preview() {
            eprintln!("Could not display Item: {error}");
        }
    })
}

pub(super) fn run() -> io::Result<()> {
    let renderer = ConsoleRenderer::new();
    if std::env::var_os("HEADLESS").is_some() {
        return preview();
    }
    renderer.enter_alt_screen()?;
    preview().and(renderer.leave_alt_screen())
}

fn row(
    line: &Line,
    controls: &[Selectable],
    selected: usize,
    width: usize,
) -> StyledContent<String> {
    match line {
        Line::Heading(text) => text.clone().bold(),
        Line::Body(text) => text.clone().stylize(),
        Line::Muted(text) => text.clone().dim(),
        Line::Colored { line, .. } => row(line, controls, selected, width),
        Line::Separator => "─".repeat(width).dim(),
        Line::Button(i) if *i == selected => format!("> [{}]", controls[*i].label()).reverse(),
        Line::Button(i) => format!("  [{}]", controls[*i].label()).stylize(),
        _ => String::new().stylize(),
    }
}

fn preview() -> io::Result<()> {
    let status = Rc::new(RefCell::new(READY.to_owned()));
    let next = status.clone();
    let mut core = CoreMikui::new().child(items(move |message| *next.borrow_mut() = message));
    let mut app = ConsoleApp::new()?;
    let mut output = RetainedPresenter::new(io::stdout());
    // Paging can reveal passive rows between the two action stops. Resume
    // following the selection on traversal, activation or reflow.
    let mut page_offset = None;
    loop {
        let size = app.renderer().size();
        let width = usize::from(size.0.saturating_sub(1));
        let mut lines = Vec::new();
        let mut controls = Vec::new();
        walk_tree_with_width(
            core.tree(),
            &mut lines,
            &mut controls,
            ScrollWindow::default(),
            width,
        );
        let selected = app.selected_index();
        let focus = lines
            .iter()
            .position(|line| *line == Line::Button(selected))
            .unwrap_or_default();
        let height = usize::from(size.1.saturating_sub(2));
        let last = lines.len().saturating_sub(height);
        let offset = page_offset
            .unwrap_or_else(|| (focus + 1).saturating_sub(height))
            .min(last);
        let mut rows = vec!["Item Tab PgUp/Dn q Quit".to_owned().bold()];
        rows.extend(
            lines
                .iter()
                .skip(offset)
                .take(height)
                .map(|line| row(line, &controls, selected, width)),
        );
        rows.push(status.borrow().clone().bold());
        if std::env::var_os("HEADLESS").is_some() {
            return RetainedPresenter::new(io::sink())
                .present(size, &rows)
                .map(|_| ());
        }
        output.present(size, &rows)?;
        let key = match event::read()? {
            Event::Resize(..) => {
                page_offset = None;
                continue;
            }
            Event::Key(key) if key.kind != KeyEventKind::Release => key.code,
            _ => continue,
        };
        // Overlap by one line so a title and its description can be
        // read together even if they straddle a page boundary.
        let step = height.saturating_sub(1).max(1);
        match key {
            KeyCode::Esc | KeyCode::Char('q') => return Ok(()),
            KeyCode::PageDown => page_offset = Some((offset + step).min(last)),
            KeyCode::PageUp => page_offset = Some(offset.saturating_sub(step)),
            KeyCode::Tab | KeyCode::Down => {
                page_offset = None;
                app.select_next(controls.len());
            }
            KeyCode::BackTab | KeyCode::Up => {
                page_offset = None;
                app.select_prev(controls.len());
            }
            KeyCode::Enter | KeyCode::Char(' ') => {
                page_offset = None;
                if let Some(action) = controls.get(selected).and_then(Selectable::on_activate) {
                    core.tree_mut().fire_action(action);
                }
            }
            _ => {}
        }
    }
}
