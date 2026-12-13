//! Application-owned bounded projection of the public core policies. Uses the
//! established Console Calendar rows and Dropdown host/overlay structure only.
use crossterm::{
    cursor::{Hide, MoveTo, Show},
    event::{Event, KeyCode, KeyEvent, KeyEventKind, KeyModifiers},
    queue,
    style::Print,
    terminal::{Clear, ClearType},
};
use mikui_core::{
    geometry::{Point, Rect, Size},
    headless::{Calendar, CalendarDate, CalendarRange, DatePicker, Focusable, HeadlessComponent},
    overlay::{place_anchored, Anchor, OverlayStack, Side},
};
use mikui_runtime::NodeId;
use std::{
    cell::RefCell,
    io::{self, Write},
    rc::Rc,
};

fn node(index: u32) -> NodeId {
    NodeId::from_raw(index, 0)
}
const BEFORE: u32 = 1;
const TRIGGER: u32 = 2;
const AFTER: u32 = 3;
const PANEL: u32 = 4;
const PREVIOUS: u32 = 5;
const DAY: u32 = 6;
const NEXT: u32 = 7;
const CLEAR: u32 = 8;
const MIN_COLUMNS: u16 = 43;
const MIN_ROWS: u16 = 16;

pub(super) struct Recipe {
    picker: DatePicker,
    calendar: Calendar,
    stack: OverlayStack,
    focus: Option<NodeId>,
    size: (u16, u16),
    pending: Rc<RefCell<Vec<Option<CalendarDate>>>>,
    changes: usize,
    reopen: bool,
}
impl Recipe {
    pub(super) fn new() -> Self {
        let pending = Rc::new(RefCell::new(Vec::new()));
        let callbacks = pending.clone();
        let date = |month, day| CalendarDate::new(2024, month, day).unwrap();
        Self {
            picker: DatePicker::new(),
            calendar: Calendar::new(
                date(1, 31),
                CalendarRange::new(date(1, 15), date(3, 3)).unwrap(),
            )
            .on_change(move |date| callbacks.borrow_mut().push(date)),
            stack: OverlayStack::new(),
            focus: Some(node(BEFORE)),
            size: (0, 0),
            pending,
            changes: 0,
            reopen: false,
        }
    }
    fn available(&self) -> bool {
        self.size.0 >= MIN_COLUMNS && self.size.1 >= MIN_ROWS
    }
    fn top(&self) -> bool {
        self.stack.top_node() == Some(node(PANEL))
    }
    fn panel(&self) -> Rect {
        // Bottom/right anchor exercises shared flip/clamp. Last column stays
        // unused, including at the minimum size, to prevent terminal wrapping.
        place_anchored(
            Anchor::Element(Rect::new(
                Point::new(f32::from(self.size.0 - 20), f32::from(self.size.1 - 1)),
                Size::new(18.0, 1.0),
            )),
            Size::new(42.0, 11.0),
            Side::Bottom,
            0.0,
            Size::new(f32::from(self.size.0 - 1), f32::from(self.size.1)),
        )
    }
    fn stops(&self) -> Vec<NodeId> {
        let mut stops = Vec::new();
        if self.calendar.can_previous() {
            stops.push(node(PREVIOUS));
        }
        stops.push(node(DAY));
        if self.calendar.can_next() {
            stops.push(node(NEXT));
        }
        stops.push(node(CLEAR));
        stops
    }
    fn set_focus(&mut self, focus: Option<NodeId>) {
        self.focus = focus;
        self.calendar.blur();
        if self.picker.is_open() && focus == Some(node(DAY)) {
            self.calendar.focus();
        }
    }
    fn refresh(&mut self) {
        if self.top() {
            self.stack.set_top_rect(self.panel());
            // Ownership includes all local controls; stops() governs current
            // keyboard availability without replacing the overlay life.
            if !self.stops().iter().any(|id| Some(*id) == self.focus) {
                self.set_focus(Some(node(DAY)));
            }
        }
    }
    pub(super) fn resize(&mut self, columns: u16, rows: u16) {
        self.size = (columns, rows);
        if !self.available() {
            self.close();
        } else {
            self.refresh();
        }
    }
    fn open(&mut self) {
        if !self.available() || self.calendar.is_disabled() {
            return;
        }
        if self.picker.is_open() {
            self.refresh();
            return;
        }
        if self.picker.open(&mut self.calendar) {
            self.stack.push(self.picker.entry(
                node(PANEL),
                self.focus,
                self.panel(),
                vec![node(PREVIOUS), node(DAY), node(NEXT), node(CLEAR)],
            ));
            self.set_focus(Some(node(DAY)));
        }
    }
    pub(super) fn close(&mut self) {
        let was_top = self.top();
        self.picker.close(&mut self.calendar);
        self.calendar.blur();
        if let Some(entry) = self.stack.remove(node(PANEL)) {
            if was_top {
                self.set_focus(entry.trigger);
            }
        }
    }
    fn tab_host(&mut self, backward: bool) {
        let current = self.focus.map(|id| id.index());
        self.set_focus(Some(node(match (current, backward) {
            (Some(TRIGGER), false) | (Some(BEFORE), true) => AFTER,
            (Some(AFTER), false) | (Some(TRIGGER), true) | (None, false) => BEFORE,
            (Some(BEFORE), false) | (Some(AFTER), true) => TRIGGER,
            _ => AFTER,
        })));
    }
    fn tab(&mut self, backward: bool) {
        let stops = self.stops();
        let current = stops
            .iter()
            .position(|id| Some(*id) == self.focus)
            .unwrap_or(0);
        let next = if backward {
            current.checked_sub(1)
        } else {
            Some(current + 1)
        };
        if let Some(id) = next.and_then(|i| stops.get(i)) {
            self.set_focus(Some(*id));
        } else {
            self.close();
            self.tab_host(backward);
        }
    }
    fn key(&mut self, key: KeyEvent) -> bool {
        // Classic PTYs report independent presses without releases. Explicit
        // repeat/release events never activate; modified editing is withheld.
        if key.kind != KeyEventKind::Press {
            return false;
        }
        let tab = matches!(key.code, KeyCode::Tab | KeyCode::BackTab)
            && (key.modifiers.is_empty() || key.modifiers == KeyModifiers::SHIFT);
        if !key.modifiers.is_empty() && !tab {
            return false;
        }
        let backward = key.code == KeyCode::BackTab || key.modifiers == KeyModifiers::SHIFT;
        if self.picker.is_open() {
            if !self.top() {
                return false;
            }
            if tab {
                self.tab(backward);
                return false;
            }
            match key.code {
                KeyCode::Esc if self.stack.escape_target() == Some(node(PANEL)) => self.close(),
                KeyCode::Char('o') => self.open(), // Refresh this same life.
                KeyCode::Char('d') => {
                    self.picker.set_disabled(&mut self.calendar, true);
                    self.close();
                }
                KeyCode::Enter | KeyCode::Char(' ') => match self.focus.map(|id| id.index()) {
                    Some(PREVIOUS) => self.calendar.previous(),
                    Some(NEXT) => self.calendar.next(),
                    Some(DAY) => {
                        let date = self.calendar.state().active;
                        if self.picker.select(&mut self.calendar, date) {
                            self.close();
                        }
                    }
                    Some(CLEAR) if self.picker.clear(&mut self.calendar) => self.close(),
                    _ => {}
                },
                _ if self.focus == Some(node(DAY)) => {
                    let name = match key.code {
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
                    self.calendar.navigation_key(name);
                }
                _ => {}
            }
            if self.picker.is_open() {
                self.refresh();
            }
            return false;
        }
        if tab {
            self.tab_host(backward);
            return false;
        }
        match key.code {
            KeyCode::Char('q') => return true,
            KeyCode::Char('o') => self.open(),
            KeyCode::Char('d') => {
                let disabled = !self.calendar.is_disabled();
                self.picker.set_disabled(&mut self.calendar, disabled);
            }
            KeyCode::Char('r') => self.reopen = !self.reopen,
            KeyCode::Enter | KeyCode::Char(' ') | KeyCode::Down
                if self.focus == Some(node(TRIGGER)) =>
            {
                self.open()
            }
            _ => {}
        }
        false
    }
    /// Host callbacks run after selection, overlay cleanup and focus return.
    /// Focus loss is the terminal's outside route; focus gain never reopens.
    pub(super) fn event(&mut self, event: Event) -> bool {
        let quit = match event {
            Event::Key(key) => self.key(key),
            Event::Resize(w, h) => {
                self.resize(w, h);
                false
            }
            Event::FocusLost => {
                if self.top() && self.stack.focus_loss_dismisses(None) {
                    self.close();
                }
                self.set_focus(None);
                false
            }
            _ => false,
        };
        let changes = std::mem::take(&mut *self.pending.borrow_mut());
        self.changes += changes.len();
        if self.reopen && !changes.is_empty() {
            self.open();
        }
        quit
    }
    pub(super) fn paint(&self, out: &mut impl Write) -> io::Result<()> {
        queue!(out, Hide, Clear(ClearType::All))?;
        let focus = match self.focus.map(|id| id.index()) {
            Some(BEFORE) => "before",
            Some(TRIGGER) => "trigger",
            Some(AFTER) => "after",
            Some(PREVIOUS) => "previous",
            Some(DAY) => "day",
            Some(NEXT) => "next",
            Some(CLEAR) => "clear",
            _ => "none",
        };
        self.line(out, 0, 0, "Date Picker | Tab Enter/Space/Down O:open")?;
        self.line(
            out,
            0,
            1,
            &format!(
                "Host:{focus} Changes:{} Reopen:{}",
                self.changes, self.reopen
            ),
        )?;
        self.line(
            out,
            0,
            2,
            &format!(
                "Value:{} Disabled:{}",
                self.calendar
                    .selected()
                    .map_or_else(|| "none".into(), |d| d.to_string()),
                self.calendar.is_disabled()
            ),
        )?;
        self.line(out, 0, 3, "D:disable R:reenter Q:quit Esc:dismiss")?;
        if !self.available() {
            self.line(out, 0, 4, "Need 43x16; popup suspended")?;
            return out.flush();
        }
        self.line(out, self.size.0 - 20, self.size.1 - 1, "[ Pick date ]")?;
        let mut cursor =
            (self.focus == Some(node(TRIGGER))).then_some((self.size.0 - 18, self.size.1 - 1));
        if self.picker.is_open() && self.top() {
            let rect = self.panel();
            let (x, y) = (rect.origin.x as u16, rect.origin.y as u16);
            let s = self.calendar.state();
            self.line(
                out,
                x,
                y,
                &format!(
                    "{}-{:02}  {:<17} Next{}",
                    s.month.year(),
                    s.month.month(),
                    if self.calendar.can_previous() {
                        "Previous"
                    } else {
                        "Previous (off)"
                    },
                    if self.calendar.can_next() {
                        ""
                    } else {
                        " (off)"
                    }
                ),
            )?;
            self.line(out, x, y + 2, " Mo    Tu    We    Th    Fr    Sa    Su")?;
            for (i, date) in self.calendar.cells().into_iter().enumerate() {
                if let Some(date) = date {
                    let (col, row) = (x + (i % 7) as u16 * 6, y + (i / 7) as u16 + 3);
                    let text = if Some(date) == s.selected {
                        format!("[{:02}]", date.day())
                    } else if self.calendar.is_date_disabled(date) {
                        format!("({:02})", date.day())
                    } else {
                        format!(" {:02} ", date.day())
                    };
                    self.line(out, col, row, &text)?;
                    if self.focus == Some(node(DAY)) && date == s.active {
                        cursor = Some((col + 1, row));
                    }
                }
            }
            self.line(out, x, y + 9, "[ Clear ]")?;
            self.line(
                out,
                x,
                y + 10,
                &format!("Active:{} arrows Home/End PgUp/Dn", s.active),
            )?;
            match self.focus.map(|id| id.index()) {
                Some(PREVIOUS) => cursor = Some((x + 9, y)),
                Some(NEXT) => cursor = Some((x + 27, y)),
                Some(CLEAR) => cursor = Some((x + 2, y + 9)),
                _ => {}
            }
        }
        if let Some((x, y)) = cursor {
            queue!(out, MoveTo(x, y), Show)?;
        }
        out.flush()
    }
    // Static ASCII labels only; reserve the last column even at zero/tiny size.
    fn line(&self, out: &mut impl Write, x: u16, y: u16, text: &str) -> io::Result<()> {
        let width = self.size.0.saturating_sub(1).saturating_sub(x) as usize;
        if width > 0 && y < self.size.1 {
            queue!(out, MoveTo(x, y), Print(&text[..text.len().min(width)]))?;
        }
        Ok(())
    }
}

#[cfg(test)]
#[path = "tests.rs"]
mod tests;
