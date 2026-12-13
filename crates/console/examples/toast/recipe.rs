//! Bounded in-flow projection; no modal overlay, retained tree or global input.
use crossterm::{
    cursor::MoveTo,
    event::{Event, KeyCode, KeyEvent, KeyEventKind, KeyModifiers},
    queue,
    style::Print,
    terminal::{Clear, ClearType},
};
use mikui_core::headless::toast::{ToastId, ToastStack, ToastTarget, ToastVariant};
use std::{
    io::{self, Write},
    time::{Duration, Instant},
};
use unicode_segmentation::UnicodeSegmentation;
use unicode_width::UnicodeWidthStr;

const ACTIVE_CAP: usize = 8;
const VISIBLE_CAP: usize = 3;
const EXPIRY: Duration = Duration::from_secs(2);

pub(super) struct Recipe {
    stack: ToastStack,
    deadlines: Vec<(ToastId, Instant)>,
    seen: Vec<ToastId>,
    selected: Option<ToastId>,
    // The host's fixed, mounted stops survive browsing. None means blurred.
    host: Option<usize>,
    size: (u16, u16),
    announcements: usize,
    latest: String,
    expired: usize,
    actions: usize,
}

impl Recipe {
    pub(super) fn new() -> Self {
        Self {
            stack: ToastStack::new(),
            deadlines: Vec::new(),
            seen: Vec::new(),
            selected: None,
            host: Some(0),
            size: (0, 0),
            announcements: 0,
            latest: "None".into(),
            expired: 0,
            actions: 0,
        }
    }

    fn available(&self) -> bool {
        self.size.0 >= 28 && self.size.1 >= 9
    }

    // Newest first, at most three cards; a collapsed card occupies one line.
    fn visible(&self) -> Vec<ToastId> {
        if !self.available() {
            return Vec::new();
        }
        let mut budget = usize::from(self.size.1 - 6);
        self.stack
            .active()
            .iter()
            .rev()
            .take(VISIBLE_CAP)
            .take_while(|toast| {
                let height = if toast.minimised { 1 } else { 2 };
                if budget < height {
                    return false;
                }
                budget -= height;
                true
            })
            .map(|toast| toast.id)
            .collect()
    }

    fn sync(&mut self, previous: &[ToastId]) {
        let visible = self.visible();
        if let Some(id) = self.selected.filter(|id| !visible.contains(id)) {
            // Recover only to an original visible survivor, never to a new
            // notification. If none survives, return to the saved host stop.
            let index = previous.iter().position(|old| *old == id).unwrap_or(0);
            self.selected = previous
                .iter()
                .enumerate()
                .filter(|(_, old)| visible.contains(old))
                .min_by_key(|(i, _)| (i.abs_diff(index), *i < index))
                .map(|(_, old)| *old);
        }
        // A separate status observation lifetime: repaint/read/minimise and
        // history never replay notifications. Remember read arrivals silently.
        self.seen
            .retain(|id| self.stack.active().iter().any(|t| t.id == *id));
        for toast in self.stack.active() {
            if !self.seen.contains(&toast.id) {
                self.seen.push(toast.id);
                if !toast.read {
                    self.announcements += 1;
                    self.latest = format!("{:?} {}", toast.variant, toast.message);
                }
            }
        }
        self.deadlines
            .retain(|(id, _)| self.stack.active().iter().any(|t| t.id == *id));
    }

    fn push(
        &mut self,
        variant: ToastVariant,
        message: impl Into<String>,
        deadline: Option<Instant>,
    ) -> ToastId {
        let previous = self.visible();
        if self.stack.active().len() == ACTIVE_CAP {
            self.stack
                .apply(ToastTarget::Dismiss(self.stack.active()[0].id));
        }
        let id = self.stack.push(variant, message);
        if let Some(deadline) = deadline {
            self.deadlines.push((id, deadline));
        }
        self.sync(&previous);
        id
    }

    fn apply(&mut self, target: ToastTarget) -> bool {
        let previous = self.visible();
        let changed = self.stack.apply(target);
        self.sync(&previous);
        changed
    }

    pub(super) fn next_deadline(&self) -> Option<Instant> {
        self.deadlines.iter().map(|(_, deadline)| *deadline).min()
    }

    pub(super) fn expire(&mut self, now: Instant) -> bool {
        let previous = self.visible();
        let due: Vec<_> = self
            .deadlines
            .iter()
            .filter(|(_, deadline)| *deadline <= now)
            .map(|(id, _)| *id)
            .collect();
        for id in &due {
            if self.stack.apply(ToastTarget::Dismiss(*id)) {
                self.expired += 1;
            }
        }
        self.sync(&previous);
        !due.is_empty()
    }

    pub(super) fn resize(&mut self, columns: u16, rows: u16) {
        let previous = self.visible();
        self.size = (columns, rows);
        if self
            .selected
            .is_some_and(|id| !self.visible().contains(&id))
        {
            self.selected = None;
        }
        self.sync(&previous);
    }

    // A deliberately local host action, not a new ToastTarget/callback API.
    // Complete the old life (including timer + cursor cleanup) before host
    // code creates a replacement. A stale/reentrant dispatch is harmless.
    fn action(&mut self, id: ToastId, run: impl FnOnce(&mut Self)) -> bool {
        if !self.apply(ToastTarget::Dismiss(id)) {
            return false;
        }
        run(self);
        true
    }

    fn replace(&mut self, id: ToastId) {
        self.action(id, |host| {
            host.actions += 1;
            host.push(ToastVariant::Success, "Replacement", None);
        });
    }

    fn tab(&mut self, backward: bool) {
        self.selected = None;
        let host = self.host.unwrap_or(0);
        self.host = Some((host + if backward { 2 } else { 1 }) % 3);
    }

    fn key(&mut self, key: KeyEvent, now: Instant) -> bool {
        if key.kind != KeyEventKind::Press {
            return false;
        }
        let tab = matches!(key.code, KeyCode::Tab | KeyCode::BackTab)
            && (key.modifiers.is_empty() || key.modifiers == KeyModifiers::SHIFT);
        if tab {
            self.tab(key.code == KeyCode::BackTab || key.modifiers == KeyModifiers::SHIFT);
            return false;
        }
        if !key.modifiers.is_empty() {
            return false;
        }
        if let Some(id) = self.selected {
            let visible = self.visible();
            let index = visible.iter().position(|item| *item == id).unwrap_or(0);
            match key.code {
                KeyCode::Esc => self.selected = None,
                KeyCode::Down => {
                    self.selected = visible
                        .get((index + 1).min(visible.len().saturating_sub(1)))
                        .copied()
                }
                KeyCode::Up => self.selected = visible.get(index.saturating_sub(1)).copied(),
                KeyCode::Char('x') => {
                    self.apply(ToastTarget::Dismiss(id));
                }
                KeyCode::Char('r') => {
                    self.apply(ToastTarget::MarkRead(id));
                }
                KeyCode::Char('m') => {
                    self.apply(ToastTarget::ToggleMinimise(id));
                }
                KeyCode::Enter | KeyCode::Char(' ') => self.replace(id),
                _ => {}
            }
            return false;
        }
        match key.code {
            KeyCode::Char('q') => return true,
            KeyCode::Char('n') => {
                self.push(ToastVariant::Info, "Persistent", None);
            }
            KeyCode::Char('t') => {
                self.push(ToastVariant::Warning, "Timed", Some(now + EXPIRY));
            }
            KeyCode::Char('v') => {
                for i in 1..=9 {
                    self.push(ToastVariant::Info, format!("Burst {i}"), None);
                }
            }
            KeyCode::Char('b') => self.selected = self.visible().first().copied(),
            KeyCode::Char('h') => self.stack.toggle_history_visible(),
            KeyCode::Char('c') => self.stack.clear_history(),
            _ => {}
        }
        false
    }

    pub(super) fn event(&mut self, event: Event, now: Instant) -> bool {
        match event {
            Event::Key(key) => return self.key(key, now),
            Event::Resize(columns, rows) => self.resize(columns, rows),
            Event::FocusLost => {
                self.selected = None;
                self.host = None;
            }
            _ => {}
        }
        false
    }

    pub(super) fn paint(&self, output: &mut impl Write) -> io::Result<()> {
        queue!(output, Clear(ClearType::All))?;
        let host = if self.selected.is_some() {
            "browse"
        } else {
            match self.host {
                Some(0) => "before",
                Some(1) => "trigger",
                Some(_) => "after",
                None => "none",
            }
        };
        self.line(
            output,
            0,
            "Toast | N:persist T:2s V:burst B:browse H:history Q:quit",
        )?;
        self.line(
            output,
            1,
            &format!(
                "Host:{host} Actions:{} Expired:{}",
                self.actions, self.expired
            ),
        )?;
        let visible = self.visible();
        self.line(
            output,
            2,
            &format!(
                "Active:{} Unread:{} Hidden:{} History:{}",
                self.stack.active().len(),
                self.stack.unread_count(),
                self.stack.active().len() - visible.len(),
                self.stack.history().len()
            ),
        )?;
        self.line(
            output,
            3,
            &format!(
                "Announcements:{} Latest:{}",
                self.announcements, self.latest
            ),
        )?;
        self.line(
            output,
            4,
            "Browse: Up/Down R:read M:compact X:dismiss Enter:replace Esc:leave",
        )?;
        if !self.available() {
            self.line(output, 5, "Need 28x9; rows suspended")?;
        }
        let mut y = 5;
        for id in visible {
            let toast = self
                .stack
                .active()
                .iter()
                .find(|toast| toast.id == id)
                .expect("visible active ID");
            let marker = if self.selected == Some(id) { ">" } else { " " };
            self.line(
                output,
                y,
                &format!(
                    "{marker} {:?} {} [{}{}]",
                    toast.variant,
                    toast.message,
                    if toast.read { "read" } else { "unread" },
                    if toast.minimised { ",compact" } else { "" }
                ),
            )?;
            y += 1;
            if !toast.minimised {
                self.line(output, y, "  Read | Compact | Dismiss | Replace")?;
                y += 1;
            }
        }
        if self.available() && self.stack.history_visible() {
            for toast in self
                .stack
                .history()
                .iter()
                .take(usize::from(self.size.1.saturating_sub(y + 1)))
            {
                self.line(
                    output,
                    y,
                    &format!("History: {:?} {}", toast.variant, toast.message),
                )?;
                y += 1;
            }
        }
        output.flush()
    }

    // Same grapheme/cell discipline as ConsoleCarousel. Sanitize controls
    // before clipping; reserve the last column and row for autowrap/scroll.
    fn line(&self, output: &mut impl Write, y: u16, text: &str) -> io::Result<()> {
        if y >= self.size.1.saturating_sub(1) || self.size.0 <= 1 {
            return Ok(());
        }
        let text: String = text
            .chars()
            .map(|c| if c.is_control() { ' ' } else { c })
            .collect();
        let mut width = 0;
        let clipped: String = text
            .graphemes(true)
            .take_while(|g| {
                width += UnicodeWidthStr::width(*g);
                width < usize::from(self.size.0)
            })
            .collect();
        queue!(output, MoveTo(0, y), Print(clipped))
    }
}

#[cfg(test)]
#[path = "tests.rs"]
mod tests;
