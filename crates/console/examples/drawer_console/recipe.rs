use crossterm::{
    cursor::{Hide, MoveTo, Show},
    event::{Event, KeyCode, KeyEventKind, KeyModifiers},
    queue,
    style::Print,
    terminal::{Clear, ClearType},
};
use mikui_console::drawer_console::ConsoleDrawer;
use mikui_core::{
    headless::{DialogCloseRequest, DialogClosed, DialogOpenReason},
    overlay::{OverlayStack, Side},
};
use mikui_runtime::NodeId;
use std::io::{self, Write};

pub(super) fn n(index: u32) -> NodeId {
    NodeId::from_raw(index, 0)
}
pub(super) struct Recipe {
    pub drawer: ConsoleDrawer,
    pub stack: OverlayStack,
    pub focus: Option<NodeId>,
    pub dimensions: (u16, u16),
    pub disabled: bool,
    pub empty: bool,
    pub reenter: bool,
    pub saves: usize,
    pub confirms: usize,
    pub closes: usize,
    focused: bool,
    side: Side,
}

impl Recipe {
    pub fn new(side: Side) -> Self {
        Self {
            drawer: ConsoleDrawer::new(n(100)).side(side).extent(
                if matches!(side, Side::Left | Side::Right) {
                    34.0
                } else {
                    8.0
                },
            ),
            stack: OverlayStack::new(),
            focus: Some(n(9)),
            dimensions: (0, 0),
            disabled: false,
            empty: false,
            reenter: false,
            saves: 0,
            confirms: 0,
            closes: 0,
            focused: true,
            side,
        }
    }
    fn available(&self) -> bool {
        self.dimensions.0 >= 64 && self.dimensions.1 >= 12
    }
    fn owned(&self) -> Vec<NodeId> {
        if self.empty {
            vec![]
        } else {
            vec![n(1), n(2), n(3), n(4)]
        }
    }
    pub fn open(&mut self, reason: DialogOpenReason) {
        if !self.available() {
            return;
        }
        let disabled = self.disabled;
        let owned = self.owned();
        if self
            .drawer
            .open(&mut self.stack, self.dimensions, reason, owned, |id| {
                id != n(9) || !disabled
            })
            .is_some()
        {
            self.focus = None; // Background focus is now owned by the panel.
        }
    }
    fn apply_close(&mut self, closed: Option<DialogClosed>) -> bool {
        if let Some(closed) = closed {
            self.focus = closed.refocus;
            self.closes += 1;
            true
        } else {
            false
        }
    }
    pub fn close(&mut self, request: DialogCloseRequest) -> bool {
        let disabled = self.disabled;
        let available = self.available();
        let result = self.drawer.close(&mut self.stack, request, |id| {
            available && (id != n(9) || !disabled)
        });
        self.apply_close(result)
    }
    pub fn shutdown(&mut self) {
        self.close(DialogCloseRequest::Unmount);
    }
    pub fn resize(&mut self, columns: u16, rows: u16) {
        self.dimensions = (columns, rows);
        if !self.available() {
            self.shutdown();
            self.focus = None;
        } else if self.drawer.is_open() {
            let owned = self.owned();
            let disabled = self.disabled;
            self.drawer
                .refresh(&mut self.stack, self.dimensions, owned, |id| {
                    id != n(9) || !disabled
                });
        }
    }
    pub fn event(&mut self, event: Event) -> bool {
        match event {
            Event::Resize(columns, rows) => self.resize(columns, rows),
            Event::FocusLost => {
                self.focused = false;
                self.focus = None;
            }
            Event::FocusGained => self.focused = true,
            Event::Key(key) if self.focused => {
                if !self.available() {
                    return key.kind == KeyEventKind::Press
                        && key.modifiers.is_empty()
                        && key.code == KeyCode::Char('q');
                }
                let disabled = self.disabled;
                let result = self
                    .drawer
                    .key(&mut self.stack, key, |id| id != n(9) || !disabled);
                if result.consumed {
                    self.apply_close(result.closed);
                    match result.activate {
                        Some(id) if id == n(1) => {
                            self.close(DialogCloseRequest::CloseControl(id));
                        }
                        Some(id) if id == n(2) => self.saves += 1,
                        Some(id) if id == n(3) => {
                            if self.close(DialogCloseRequest::Confirm(id)) {
                                self.confirms += 1;
                                // Results/focus applied before synchronous action reentry.
                                if self.reenter {
                                    self.open(DialogOpenReason::Programmatic {
                                        return_focus: self.focus,
                                    });
                                }
                            }
                        }
                        Some(id) if id == n(4) => {
                            self.close(DialogCloseRequest::Cancel(id));
                        }
                        _ => {}
                    }
                } else if !self.drawer.is_open() && key.kind == KeyEventKind::Press {
                    let tab = matches!(key.code, KeyCode::Tab | KeyCode::BackTab)
                        && (key.modifiers.is_empty() || key.modifiers == KeyModifiers::SHIFT);
                    if tab {
                        let stops: Vec<_> = [n(8), n(9), n(10), n(11)]
                            .into_iter()
                            .filter(|id| *id != n(9) || !self.disabled)
                            .collect();
                        let backward =
                            key.code == KeyCode::BackTab || key.modifiers == KeyModifiers::SHIFT;
                        let next = match stops.iter().position(|id| Some(*id) == self.focus) {
                            Some(i) if backward => (i + stops.len() - 1) % stops.len(),
                            Some(i) => (i + 1) % stops.len(),
                            None if backward => stops.len() - 1,
                            None => 0,
                        };
                        self.focus = Some(stops[next]);
                    } else if key.modifiers.is_empty() {
                        match key.code {
                            KeyCode::Char('q') => return true,
                            KeyCode::Char('d') => {
                                self.disabled = !self.disabled;
                                if self.disabled && self.focus == Some(n(9)) {
                                    self.focus = None;
                                }
                            }
                            KeyCode::Char('e') => self.empty = !self.empty,
                            KeyCode::Char('r') => self.reenter = !self.reenter,
                            KeyCode::Char('o') => {
                                self.open(DialogOpenReason::Programmatic { return_focus: None })
                            }
                            KeyCode::Char('p') => self.open(DialogOpenReason::Programmatic {
                                return_focus: self.focus,
                            }),
                            KeyCode::Enter | KeyCode::Char(' ') => {
                                if let Some(id) = self.focus.filter(|id| [n(9), n(10)].contains(id))
                                {
                                    self.open(DialogOpenReason::Trigger(id));
                                }
                            }
                            _ => {}
                        }
                    }
                }
            }
            _ => {}
        }
        false
    }
    pub fn paint(&self, out: &mut impl Write) -> io::Result<()> {
        queue!(out, Hide, Clear(ClearType::All))?;
        let name = match self.focus.map(|id| id.index()) {
            Some(8) => "before",
            Some(9) => "open1",
            Some(10) => "open2",
            Some(11) => "after",
            _ => "none",
        };
        let status_y = if self.side == Side::Top && self.available() {
            self.dimensions.1 - 4
        } else {
            0
        };
        let status_x = if self.side == Side::Left && self.available() {
            35
        } else {
            0
        };
        for (row, line) in [
            format!(
                "Host:{name} Saves:{} Confirms:{} Closes:{}",
                self.saves, self.confirms, self.closes
            ),
            format!(
                "Disabled:{} Empty:{} Reenter:{}",
                self.disabled, self.empty, self.reenter
            ),
            "Enter/Space open; Tab; D/E/R; O/P host open; Q quit".into(),
            if self.available() {
                "Keyboard only; no pointer/drag"
            } else {
                "Need 64x12"
            }
            .into(),
        ]
        .iter()
        .enumerate()
        {
            let y = status_y + row as u16;
            if y < self.dimensions.1 && status_x < self.dimensions.0 {
                let text: String = line
                    .chars()
                    .take((self.dimensions.0 - status_x) as usize)
                    .collect();
                queue!(out, MoveTo(status_x, y), Print(text))?;
            }
        }
        let selected = if self.focused {
            self.drawer.focus()
        } else {
            None
        };
        let labels: Vec<_> = ["Close", "Save (keep open)", "Confirm", "Cancel"]
            .iter()
            .enumerate()
            .map(|(i, label)| {
                format!(
                    "{} {label}",
                    if selected == Some(n(i as u32 + 1)) {
                        ">"
                    } else {
                        " "
                    }
                )
            })
            .collect();
        let mut lines = vec!["Drawer / settings"];
        if self.empty {
            lines.push("Empty panel; Escape closes");
        } else {
            lines.extend(labels.iter().map(String::as_str));
            lines.push("Tab/Shift+Tab; Escape closes");
        }
        self.drawer.paint(&self.stack, out, &lines)?;
        if self.focused && self.drawer.is_topmost(&self.stack) {
            if let (Some(panel), Some(id)) = (self.stack.top_rect(), selected) {
                let row = if id == n(100) { 0 } else { id.index() as u16 };
                queue!(
                    out,
                    MoveTo(panel.origin.x as u16, panel.origin.y as u16 + row),
                    Show
                )?;
            }
        } else if self.focused && self.focus.is_some() && self.available() {
            queue!(out, MoveTo(status_x, status_y), Show)?;
        }
        out.flush()
    }
}
