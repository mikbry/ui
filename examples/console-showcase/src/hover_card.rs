use std::io;

use crossterm::{
    event::{self, Event, KeyCode, KeyEventKind},
    style::{StyledContent, Stylize},
};
use mikui_console::{
    components::{select_hover_card, walk_tree_with_width, ScrollWindow, Selectable},
    renderer::RetainedPresenter,
    ConsoleApp, ConsoleRenderer, Line,
};
use showcase_common::{hover_card, CoreMikui};

fn rows(core: &mut CoreMikui, selected: usize, width: u16) -> (Vec<StyledContent<String>>, usize) {
    let width = usize::from(width.saturating_sub(1));
    let mut layout = Vec::new();
    let mut controls = Vec::new();
    walk_tree_with_width(
        core.tree(),
        &mut layout,
        &mut controls,
        ScrollWindow::default(),
        width,
    );
    let trigger = controls.get(selected).and_then(|row| match row {
        Selectable::HoverCardTrigger(trigger) => Some(trigger.node),
        _ => None,
    });
    if select_hover_card(core.tree_mut(), trigger) {
        controls.clear();
        layout.clear();
        walk_tree_with_width(
            core.tree(),
            &mut layout,
            &mut controls,
            ScrollWindow::default(),
            width,
        );
    }
    let mut rows = vec!["Hover Card".to_string().bold()];
    for line in layout {
        match line {
            Line::HoverCardTrigger(i) => {
                if let Selectable::HoverCardTrigger(trigger) = &controls[i] {
                    rows.push(if i == selected {
                        format!("> {}", trigger.label).bold()
                    } else {
                        format!("  {}", trigger.label).stylize()
                    });
                }
            }
            Line::Body(text) => rows.push(text.stylize()),
            _ => {}
        }
    }
    rows.push("Tab/Arrows Select  Esc/q Close".to_string().dim());
    (rows, controls.len())
}

pub(super) fn preview() -> io::Result<()> {
    let mut core = CoreMikui::new().child(hover_card::recipe());
    let mut cursor = ConsoleApp::new()?;
    let mut output = RetainedPresenter::new(io::stdout());
    loop {
        let size = cursor.renderer().size();
        let (frame, count) = rows(&mut core, cursor.selected_index(), size.0);
        if std::env::var_os("HEADLESS").is_some() {
            return RetainedPresenter::new(Vec::new())
                .present((80, 24), &frame)
                .map(|_| ());
        }
        output.present(size, &frame)?;
        if let Event::Key(key) = event::read()? {
            if key.kind == KeyEventKind::Press {
                match key.code {
                    KeyCode::Esc | KeyCode::Char('q') => return Ok(()),
                    KeyCode::Tab | KeyCode::Down => cursor.select_next(count),
                    KeyCode::BackTab | KeyCode::Up => cursor.select_prev(count),
                    _ => {}
                }
            }
        }
    }
}

pub(super) fn run() -> io::Result<()> {
    if std::env::var_os("HEADLESS").is_some() {
        return preview();
    }
    let renderer = ConsoleRenderer::new();
    renderer.enter_alt_screen()?;
    preview().and(renderer.leave_alt_screen())
}
