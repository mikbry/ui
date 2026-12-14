use std::io;

use crossterm::{
    event::{self, Event, KeyCode, KeyEvent, KeyEventKind, KeyModifiers},
    style::{StyledContent, Stylize},
};
use mikui::{Button, Card, DataTableRow, PageSelection, Text, TextEditState, TextVariant};
use mikui_console::{
    components::{walk_tree_with_width, ScrollWindow, Selectable},
    renderer::RetainedPresenter,
    ConsoleRenderer, Line,
};
use showcase_common::data_table::{Action, CoreMikui, Payments, Projection};

#[derive(Default)]
struct Preview {
    payments: Payments,
    cursor: Option<&'static str>,
    editor: Option<TextEditState>,
}

impl Preview {
    fn move_cursor(&mut self, reverse: bool) {
        let ids: Vec<_> = self
            .payments
            .model
            .visible()
            .filter(|row| !row.disabled())
            .map(|row| row.id)
            .collect();
        let current = ids.iter().position(|&id| Some(id) == self.cursor);
        self.cursor = if ids.is_empty() {
            None
        } else {
            let index = match (current, reverse) {
                (Some(i), true) => (i + ids.len() - 1) % ids.len(),
                (Some(i), false) => (i + 1) % ids.len(),
                (None, true) => ids.len() - 1,
                (None, false) => 0,
            };
            Some(ids[index])
        };
    }

    fn key(&mut self, key: KeyEvent) -> bool {
        if key.kind == KeyEventKind::Release {
            return true;
        }
        if let Some(editor) = &mut self.editor {
            match key.code {
                KeyCode::Esc | KeyCode::Enter => {
                    self.editor = None;
                    return true;
                }
                KeyCode::Backspace => editor.backspace(),
                KeyCode::Delete => editor.delete(),
                KeyCode::Left => editor.move_left(false),
                KeyCode::Right => editor.move_right(false),
                KeyCode::Home => editor.move_home(false),
                KeyCode::End => editor.move_end(false),
                KeyCode::Char('u') if key.modifiers.contains(KeyModifiers::CONTROL) => {
                    editor.select_all();
                    editor.backspace();
                }
                KeyCode::Char(c) if !c.is_control() => editor.insert_char(c),
                _ => return true,
            }
            self.payments.model.set_filter(editor.text());
        } else {
            let model = &self.payments.model;
            match key.code {
                KeyCode::Char('q') | KeyCode::Esc => return false,
                KeyCode::Char('/') => self.editor = Some(TextEditState::new(model.filter())),
                KeyCode::Up | KeyCode::BackTab => self.move_cursor(true),
                KeyCode::Down | KeyCode::Tab => self.move_cursor(false),
                KeyCode::Left | KeyCode::PageUp => {
                    self.payments.dispatch(Action::Page(model.page() - 1))
                }
                KeyCode::Right | KeyCode::PageDown => {
                    self.payments.dispatch(Action::Page(model.page() + 1))
                }
                KeyCode::Char('s') => self.payments.dispatch(Action::Sort),
                KeyCode::Char('a') => self.payments.dispatch(Action::SelectPage(
                    model.page_selection() != PageSelection::All,
                )),
                KeyCode::Char(' ') | KeyCode::Enter => {
                    if let Some(id) = self.cursor {
                        self.payments
                            .dispatch(Action::Select(id, !model.is_selected(id)));
                    }
                }
                _ => {}
            }
        }
        if !self
            .payments
            .model
            .visible()
            .any(|r| Some(r.id) == self.cursor)
        {
            self.move_cursor(false);
        }
        true
    }

    fn rows(&self, width: u16) -> Vec<StyledContent<String>> {
        let core = CoreMikui::new()
            .child(self.payments.filter())
            .child(self.payments.results(Projection::Console));
        let mut layout = Vec::new();
        let mut controls = Vec::new();
        walk_tree_with_width(
            core.tree(),
            &mut layout,
            &mut controls,
            ScrollWindow::default(),
            usize::from(width.saturating_sub(3)),
        );
        let mut rows = vec!["Data Table  / Filter  s Sort  a Select page  q/Esc Close"
            .to_string()
            .bold()];
        let mut visible = self.payments.model.visible();
        let mut pages = Vec::new();
        for line in layout {
            match line {
                Line::TextField(index) => {
                    if let Selectable::TextField(field) = &controls[index] {
                        if let Some(editor) = &self.editor {
                            let (before, after) = field.value.split_at(editor.caret());
                            rows.push(format!("Filter: {before}|{after}").reverse());
                        } else {
                            rows.push(format!("Filter: {}", field.value).stylize());
                        }
                    }
                }
                Line::TableHeaderRow(text) => rows.push(format!("  {text}").bold()),
                Line::TableRule(text) => rows.push(format!("  {text}").dim()),
                Line::TableRow(text) => {
                    let row = visible.next();
                    rows.push(if row.is_some_and(|r| r.disabled()) {
                        format!("  {text}").dim()
                    } else if self.editor.is_none()
                        && row.is_some_and(|r| Some(r.id) == self.cursor)
                    {
                        format!("> {text}").reverse()
                    } else {
                        format!("  {text}").stylize()
                    });
                }
                Line::Body(text) => rows.push(text.stylize()),
                Line::Button(index) => {
                    let button = &controls[index];
                    pages.push(if button.on_activate().is_some() {
                        format!("[{}]", button.label())
                    } else {
                        button.label().to_string()
                    });
                }
                _ => {}
            }
        }
        rows.push(pages.join("  ").stylize());
        rows.push(
            if self.editor.is_some() {
                "Enter/Esc Done  Ctrl-U Clear"
            } else {
                "Up/Down Move  Space Select  Left/Right Page"
            }
            .to_string()
            .dim(),
        );
        rows
    }
}

pub(super) fn section() -> Card {
    Card::new()
        .class("p-6")
        .child(Text::new("Data display").variant(TextVariant::Heading2))
        .child(Button::new("Data Table").on_press(|| {
            // The showcase already owns raw mode, mouse capture and cursor
            // restoration. Return to its selected button on q or Escape.
            if let Err(error) = preview() {
                eprintln!("Could not display Data Table: {error}");
            }
        }))
}

fn preview() -> io::Result<()> {
    let mut preview = Preview::default();
    preview.move_cursor(false);
    let renderer = ConsoleRenderer::new();
    let mut output = RetainedPresenter::new(io::stdout());
    loop {
        let size = renderer.size();
        output.present(size, &preview.rows(size.0))?;
        if let Event::Key(key) = event::read()? {
            if !preview.key(key) {
                return Ok(());
            }
        }
    }
}

pub(super) fn run() -> io::Result<()> {
    if std::env::var_os("HEADLESS").is_some() {
        let mut output = RetainedPresenter::new(Vec::new());
        output.present((80, 24), &Preview::default().rows(80))?;
        return Ok(());
    }
    let renderer = ConsoleRenderer::new();
    renderer.enter_alt_screen()?;
    preview().and(renderer.leave_alt_screen())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn retained_rows_follow_keyboard_and_skip_disabled_payments() {
        let mut preview = Preview::default();
        let press = |preview: &mut Preview, code| assert!(preview.key(KeyEvent::from(code)));
        press(&mut preview, KeyCode::Down);
        press(&mut preview, KeyCode::Char(' '));
        let mut out = RetainedPresenter::new(Vec::new());
        out.present((80, 24), &preview.rows(80)).unwrap();
        assert_eq!(out.present((80, 24), &preview.rows(80)).unwrap(), 0);
        let text = String::from_utf8_lossy(out.get_ref());
        assert!(
            text.contains("ken99@example.com")
                && text.contains("[x]")
                && text.contains("1 of 5 rows selected"),
            "{text}"
        );
        press(&mut preview, KeyCode::Right);
        press(&mut preview, KeyCode::Down);
        assert_eq!(preview.cursor, Some("5kma53ae"));
        press(&mut preview, KeyCode::Char('a'));
        press(&mut preview, KeyCode::Char('s'));
        assert_eq!(preview.payments.summary(), "2 of 5 rows selected");
        press(&mut preview, KeyCode::Char('/'));
        press(&mut preview, KeyCode::Char('q'));
        assert_eq!(preview.cursor, None);
        press(&mut preview, KeyCode::Backspace);
        press(&mut preview, KeyCode::Enter);
        assert_eq!(preview.payments.summary(), "2 of 5 rows selected");
        assert!(!preview.key(KeyEvent::from(KeyCode::Char('q'))));
    }
}
