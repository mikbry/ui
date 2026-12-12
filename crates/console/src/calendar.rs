//! Cursor/keyboard Calendar projection. No terminal mouse capture or terminal
//! accessibility claim. The host owns raw mode, alternate screen and event loop.
use crossterm::{
    cursor::{Hide, MoveTo, Show},
    event::{KeyCode, KeyEvent, KeyEventKind, KeyModifiers},
    queue,
    style::Print,
    terminal::{Clear, ClearType},
};
use mikui_core::headless::{Calendar, Focusable, HeadlessComponent};
use std::io::{self, Write};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CalendarFocus {
    Previous,
    Day,
    Next,
}
pub struct ConsoleCalendar {
    model: Calendar,
    focus: Option<CalendarFocus>,
    size: Option<(u16, u16)>,
}
impl ConsoleCalendar {
    pub fn new(mut model: Calendar) -> Self {
        model.blur();
        Self {
            model,
            focus: None,
            size: None,
        }
    }
    pub fn model(&self) -> &Calendar {
        &self.model
    }
    /// Call refresh before the next input/paint after host structural changes.
    pub fn model_mut(&mut self) -> &mut Calendar {
        &mut self.model
    }
    pub fn focus(&self) -> Option<CalendarFocus> {
        self.focus
    }
    pub fn set_focus(&mut self, focus: Option<CalendarFocus>) {
        self.focus = if self.size.is_some() { focus } else { None };
        self.model.blur();
        if self.focus == Some(CalendarFocus::Day) {
            self.model.focus();
        }
    }
    /// Below 42x12 there are no actionable regions. Resize does not select a
    /// date. A hidden/suspended projection must be refreshed before input.
    pub fn refresh(&mut self, width: u16, height: u16) {
        self.size = (width >= 42 && height >= 12).then_some((width, height));
        if self.size.is_none() {
            self.set_focus(None);
        }
    }
    pub fn suspend(&mut self) {
        self.size = None;
        self.set_focus(None);
    }
    /// Returns consumption. Tab/BackTab traverse the three local stops and
    /// return false at either edge so the containing host can take focus.
    /// Releases and modified editing keys are not Calendar actions.
    pub fn key(&mut self, event: KeyEvent) -> bool {
        if self.size.is_none() || event.kind == KeyEventKind::Release {
            return false;
        }
        if event.modifiers.intersects(
            KeyModifiers::CONTROL
                | KeyModifiers::ALT
                | KeyModifiers::SUPER
                | KeyModifiers::HYPER
                | KeyModifiers::META,
        ) {
            return false;
        }
        let backward = event.code == KeyCode::BackTab
            || (event.code == KeyCode::Tab && event.modifiers == KeyModifiers::SHIFT);
        if event.code == KeyCode::Tab || backward {
            let next = match (self.focus, backward) {
                (None, false) => Some(CalendarFocus::Previous),
                (None, true) => Some(CalendarFocus::Next),
                (Some(CalendarFocus::Previous), false) | (Some(CalendarFocus::Next), true) => {
                    Some(CalendarFocus::Day)
                }
                (Some(CalendarFocus::Day), false) => Some(CalendarFocus::Next),
                (Some(CalendarFocus::Day), true) => Some(CalendarFocus::Previous),
                _ => None,
            };
            self.set_focus(next);
            return next.is_some();
        }
        if !event.modifiers.is_empty() {
            return false;
        }
        if matches!(event.code, KeyCode::Enter | KeyCode::Char(' ')) {
            // Terminal presses generally have no matching release. Repeats
            // never reactivate selection or month controls.
            if event.kind == KeyEventKind::Repeat {
                return self.focus.is_some();
            }
            match self.focus {
                Some(CalendarFocus::Previous) => self.model.previous(),
                Some(CalendarFocus::Next) => self.model.next(),
                Some(CalendarFocus::Day) => {
                    self.model.select(self.model.state().active);
                }
                None => return false,
            }
            return true;
        }
        if self.focus != Some(CalendarFocus::Day) {
            return false;
        }
        let key = match event.code {
            KeyCode::Left => "ArrowLeft",
            KeyCode::Right => "ArrowRight",
            KeyCode::Up => "ArrowUp",
            KeyCode::Down => "ArrowDown",
            KeyCode::Home => "Home",
            KeyCode::End => "End",
            KeyCode::PageUp => "PageUp",
            KeyCode::PageDown => "PageDown",
            _ => return false,
        };
        self.model.navigation_key(key)
    }
    /// Plain 42-column rows; selected `[dd]`, disabled `(dd)`, active focus uses
    /// the real terminal cursor. Painting never mutates model or selection.
    pub fn paint(&self, out: &mut impl Write) -> io::Result<()> {
        queue!(out, Hide, MoveTo(0, 0), Clear(ClearType::All))?;
        if self.size.is_none() {
            queue!(out, Print("Calendar needs 42 x 12"))?;
            return out.flush();
        }
        let s = self.model.state();
        queue!(
            out,
            Print(format!(
                "{:04}-{:02}  {:<17} Next{}",
                s.month.year(),
                s.month.month(),
                if self.model.can_previous() {
                    "Previous"
                } else {
                    "Previous (off)"
                },
                if self.model.can_next() { "" } else { " (off)" }
            )),
            MoveTo(0, 2),
            Print(" Mo    Tu    We    Th    Fr    Sa    Su")
        )?;
        let mut cursor = None;
        for (i, date) in self.model.cells().into_iter().enumerate() {
            if let Some(date) = date {
                let col = (i % 7) as u16 * 6;
                let row = (i / 7) as u16 + 3;
                let text = if Some(date) == s.selected {
                    format!("[{:02}]", date.day())
                } else if self.model.is_date_disabled(date) {
                    format!("({:02})", date.day())
                } else {
                    format!(" {:02} ", date.day())
                };
                queue!(out, MoveTo(col, row), Print(text))?;
                if self.focus == Some(CalendarFocus::Day) && date == s.active {
                    cursor = Some((col + 1, row));
                }
            }
        }
        queue!(
            out,
            MoveTo(0, 10),
            Print("Tab; arrows; PgUp/PgDn; Enter; q exits")
        )?;
        match self.focus {
            Some(CalendarFocus::Previous) => cursor = Some((9, 0)),
            Some(CalendarFocus::Next) => cursor = Some((27, 0)),
            _ => {}
        }
        if let Some((col, row)) = cursor {
            queue!(out, MoveTo(col, row), Show)?;
        }
        out.flush()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use mikui_core::headless::{CalendarDate, CalendarRange};
    #[test]
    fn terminal_keys_resize_and_focus_use_shared_model() {
        let d = |m, day| CalendarDate::new(2024, m, day).unwrap();
        let mut c = ConsoleCalendar::new(Calendar::new(
            d(1, 31),
            CalendarRange::new(d(1, 15), d(3, 3)).unwrap(),
        ));
        let key = |code| KeyEvent::new(code, KeyModifiers::NONE);
        assert!(!c.key(key(KeyCode::Right)));
        c.refresh(80, 24);
        c.set_focus(Some(CalendarFocus::Day));
        assert!(c.key(key(KeyCode::Right)));
        assert_eq!(c.model.state().active, d(2, 1));
        c.key(key(KeyCode::Down));
        assert_eq!(c.model.state().active, d(2, 8));
        c.key(key(KeyCode::Enter));
        assert_eq!(c.model.selected(), Some(d(2, 8)));
        let mut bytes = Vec::new();
        c.paint(&mut bytes).unwrap();
        assert!(String::from_utf8(bytes).unwrap().contains("[08]"));
        assert!(!c.key(KeyEvent::new(KeyCode::Right, KeyModifiers::CONTROL)));
        c.key(key(KeyCode::Tab));
        assert_eq!(c.focus(), Some(CalendarFocus::Next));
        assert!(!c.key(key(KeyCode::Tab)));
        assert_eq!(c.focus(), None);
        c.set_focus(Some(CalendarFocus::Day));
        c.refresh(20, 8);
        assert_eq!(c.focus(), None);
        assert!(!c.key(key(KeyCode::Enter)));
        c.refresh(80, 24);
        c.set_focus(Some(CalendarFocus::Day));
        c.model_mut().set_disabled(true);
        assert!(!c.key(key(KeyCode::Left)));
        let mut bytes = Vec::new();
        c.paint(&mut bytes).unwrap();
        assert!(String::from_utf8(bytes).unwrap().contains("[08]"));
        c.suspend();
        assert!(!c.key(key(KeyCode::Right)));
    }
}
