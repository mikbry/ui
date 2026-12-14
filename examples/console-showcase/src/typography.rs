use std::io;

use crossterm::{
    event::{self, Event, KeyCode, KeyEventKind},
    style::{StyledContent, Stylize},
};
use mikui::{Button, TextVariant};
use mikui_console::{
    components::{walk_tree_with_width, ScrollWindow},
    renderer::RetainedPresenter,
    terminal_text::clip_to_columns,
    ConsoleRenderer, Line,
};
use showcase_common::{
    typography::{examples, Block},
    CoreMikui,
};

type Row = StyledContent<String>;

// Prefer a word boundary. Split long words only between whole graphemes.
fn wrap(rows: &mut Vec<Row>, row: Row, width: usize) {
    let mut rest = row.content().as_str();
    while !rest.is_empty() {
        let prefix = clip_to_columns(rest, width);
        if prefix.is_empty() {
            break;
        }
        let line = if rest[prefix.len()..].starts_with(|c: char| !c.is_whitespace()) {
            prefix.rsplit_once(' ').map_or(prefix, |(line, _)| line)
        } else {
            prefix
        };
        rows.push(row.style().apply(line.to_owned()));
        rest = rest[line.len()..].trim_start();
    }
}

fn rows(columns: u16) -> Vec<Row> {
    // The presenter reserves the last column to prevent terminal autowrap.
    let width = usize::from(columns.saturating_sub(1));
    let mut rows = Vec::new();
    for block in examples() {
        match block {
            Block::Text(text) => {
                let content = text.content().to_owned();
                let variant = *text.text_variant();
                let row = if let Some(level) = variant.heading_level() {
                    format!("{} {content}", "#".repeat(level.into())).bold()
                } else if variant == TextVariant::Code {
                    format!("`{content}`").reverse()
                } else if variant == TextVariant::Caption {
                    content.dim()
                } else if text.class_name().contains("font-semibold") {
                    content.bold()
                } else {
                    content.stylize()
                };
                wrap(&mut rows, row, width);
            }
            Block::Quote(text) => wrap(&mut rows, format!("> {}", text.content()).italic(), width),
            Block::List(items) => {
                for item in items {
                    wrap(&mut rows, format!("- {item}").stylize(), width);
                }
            }
            Block::Table(table) => {
                let core = CoreMikui::new().child(table);
                let mut lines = Vec::new();
                walk_tree_with_width(
                    core.tree(),
                    &mut lines,
                    &mut Vec::new(),
                    ScrollWindow::default(),
                    width,
                );
                for line in lines {
                    match line {
                        Line::TableHeaderRow(text) => rows.push(text.bold()),
                        Line::TableRule(text) => rows.push(text.dim()),
                        Line::TableRow(text) => rows.push(text.stylize()),
                        _ => {}
                    }
                }
            }
        }
        rows.push(String::new().stylize());
    }
    rows.pop();
    rows
}

pub(super) fn launcher() -> Button {
    Button::new("Typography").on_press(|| {
        if let Err(error) = preview() {
            eprintln!("Could not display Typography: {error}");
        }
    })
}

fn preview() -> io::Result<()> {
    let renderer = ConsoleRenderer::new();
    let mut output = RetainedPresenter::new(io::stdout());
    let mut offset = 0usize;
    let mut columns = renderer.size().0;
    let mut document = rows(columns);
    loop {
        let size = renderer.size();
        if size.0 != columns {
            columns = size.0;
            document = rows(columns);
        }
        let page = usize::from(size.1.saturating_sub(1)).max(1);
        let end = document.len().saturating_sub(page);
        offset = offset.min(end);
        let mut frame = vec!["Typography  Up/Down Scroll  q/Esc Close".to_owned().bold()];
        frame.extend(document.iter().skip(offset).take(page).cloned());
        output.present(size, &frame)?;
        if let Event::Key(key) = event::read()? {
            if key.kind == KeyEventKind::Release {
                continue;
            }
            match key.code {
                KeyCode::Esc | KeyCode::Char('q') => return Ok(()),
                KeyCode::Up => offset = offset.saturating_sub(1),
                KeyCode::Down => offset += 1,
                KeyCode::PageUp => offset = offset.saturating_sub(page),
                KeyCode::PageDown => offset += page,
                KeyCode::Home => offset = 0,
                KeyCode::End => offset = end,
                _ => {}
            }
        }
    }
}

pub(super) fn run() -> io::Result<()> {
    if std::env::var_os("HEADLESS").is_some() {
        RetainedPresenter::new(Vec::new()).present((80, 40), &rows(80))?;
        return Ok(());
    }
    let renderer = ConsoleRenderer::new();
    renderer.enter_alt_screen()?;
    preview().and(renderer.leave_alt_screen())
}

#[cfg(test)]
mod tests {
    use super::*;
    use mikui_console::terminal_text::column_width;

    #[test]
    fn narrow_document_preserves_words_and_graphemes() {
        let mut document = rows(40);
        wrap(&mut document, "é 👩‍💻界e\u{301}".to_owned().bold(), 2);
        assert!(document
            .iter()
            .all(|line| column_width(line.content()) <= 39));
        let lines: Vec<_> = document
            .iter()
            .map(|line| line.content().as_str())
            .collect();
        assert!(lines.ends_with(&["é", "👩‍💻", "界", "e\u{301}"]));
        let text = lines.join(" ");
        for phrase in [
            "# Taxing Laughter: The Joke Tax Chronicles",
            "#### People stopped telling jokes",
            "repealed the joke tax.",
            "People's happiness",
            "20 gold coins",
            "@radix-ui/react-alert-dialog",
            "Enter your email address.",
        ] {
            assert!(text.contains(phrase), "{text}");
        }
    }
}
