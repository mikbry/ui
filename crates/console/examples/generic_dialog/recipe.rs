use std::io::{self, Write};

use crossterm::{
    cursor::MoveTo,
    event::{Event, KeyCode, KeyEventKind, KeyModifiers},
    queue,
    style::Print,
    terminal::{Clear, ClearType},
};
use mikui_console::generic_dialog::{ConsoleDialogCloseRequest as Request, ConsoleDialogLayer};
use mikui_core::{
    geometry::{Point, Rect, Size},
    headless::{DialogCloseReason as Reason, DialogClosed, DialogOpenReason as Open},
    overlay::{DismissOn, OverlayEntry},
};
use mikui_runtime::NodeId;

fn n(i: u32) -> NodeId {
    NodeId::from_raw(i, 0)
}
const CONTROLS: [(u32, &str); 7] = [
    (1, "Edit (keep open)"),
    (2, "Cancel"),
    (3, "Confirm"),
    (4, "Close"),
    (5, "Confirm and reopen"),
    (6, "Nested Dialog"),
    (7, "Foreign overlay"),
];

pub struct Recipe {
    layer: ConsoleDialogLayer,
    viewport: (u16, u16),
    focus: Option<NodeId>,
    disabled: bool,
    removed: bool,
    empty: bool,
    active: bool,
    consume_escape: bool,
    opens: usize,
    actions: usize,
    closes: usize,
    edits: usize,
    stale: usize,
    foreign_actions: usize,
    last: &'static str,
}

impl Recipe {
    pub fn new() -> Self {
        let mut layer = ConsoleDialogLayer::new();
        layer.mount(n(10));
        layer.mount(n(20));
        Self {
            layer,
            viewport: (80, 12),
            focus: Some(n(8)),
            disabled: false,
            removed: false,
            empty: false,
            active: true,
            consume_escape: false,
            opens: 0,
            actions: 0,
            closes: 0,
            edits: 0,
            stale: 0,
            foreign_actions: 0,
            last: "None",
        }
    }
    fn enough(&self) -> bool {
        self.viewport.0 >= 64 && self.viewport.1 >= 12
    }
    pub fn is_open(&self) -> bool {
        self.layer.is_open(n(10))
    }
    fn owned(&self) -> Vec<NodeId> {
        if self.empty {
            vec![]
        } else {
            CONTROLS.iter().map(|(i, _)| n(*i)).collect()
        }
    }
    fn refresh(&mut self) {
        let (disabled, removed) = (self.disabled, self.removed);
        let eligible = |id| id != n(9) || (!disabled && !removed);
        self.layer
            .refresh(n(10), self.viewport, self.owned(), eligible);
        self.layer
            .refresh(n(20), self.viewport, vec![n(21), n(22)], eligible);
    }
    pub fn resize(&mut self, columns: u16, rows: u16) {
        self.viewport = (columns, rows);
        if !self.enough() {
            for id in [n(20), n(10)] {
                if let Some(token) = self.layer.generation(id) {
                    let (disabled, removed) = (self.disabled, self.removed);
                    if let Some(c) = self
                        .layer
                        .request_close(&token, Request::Programmatic, |id| {
                            id != n(9) || (!disabled && !removed)
                        })
                    {
                        self.closed(c);
                    }
                }
            }
        }
        self.refresh();
    }
    fn open(&mut self, reason: Open) {
        if !self.enough() {
            return;
        }
        self.layer.mount(n(10));
        let (disabled, removed) = (self.disabled, self.removed);
        if let Some(opened) = self
            .layer
            .open(n(10), reason, self.viewport, self.owned(), |id| {
                id != n(9) || (!disabled && !removed)
            })
        {
            self.focus = Some(opened.focus);
            self.opens += 1;
        }
    }
    fn closed(&mut self, closed: DialogClosed) {
        self.closes += 1;
        self.last = match closed.reason {
            Reason::CloseControl(_) => "CloseControl",
            Reason::Cancel(_) => "Cancel",
            Reason::Confirm(_) => {
                self.actions += 1;
                "Confirm"
            }
            Reason::Escape => "Escape",
            Reason::Programmatic => "Programmatic",
            Reason::Unmount => "Unmount",
            Reason::OutsidePress => "OutsidePress",
        };
        if let Some(target) = closed.refocus {
            self.focus = Some(target);
        } else if self.layer.stack().is_empty() {
            self.focus = None;
        }
        if let Some(target) = self.layer.focus() {
            self.focus = Some(target);
        }
    }

    pub fn event(&mut self, event: Event) -> bool {
        match event {
            Event::Resize(c, r) => self.resize(c, r),
            Event::FocusLost => self.active = false, // Modal blur never dismisses.
            Event::FocusGained => self.active = true,
            Event::Key(key) => {
                self.refresh();
                let (disabled, removed) = (self.disabled, self.removed);
                let handled = self.consume_escape && key.code == KeyCode::Esc;
                if handled && key.kind == KeyEventKind::Press {
                    self.consume_escape = false;
                }
                let result = self
                    .layer
                    .key(key, handled, |id| id != n(9) || (!disabled && !removed));
                if let Some(closed) = result.closed {
                    self.closed(closed);
                    return false;
                }
                if let Some((token, control)) = result.activate {
                    if control == n(1) || control == n(21) {
                        self.edits += 1;
                    }
                    let request = match control {
                        id if id == n(2) => Some(Request::Cancel(id)),
                        id if id == n(3) || id == n(5) => Some(Request::Confirm(id)),
                        id if id == n(4) || id == n(22) => Some(Request::CloseControl(id)),
                        _ => None,
                    };
                    if let Some(request) = request {
                        if let Some(c) = self.layer.request_close(&token, request, |id| {
                            id != n(9) || (!disabled && !removed)
                        }) {
                            self.closed(c); // focus/state committed before reentry
                            if control == n(5) {
                                self.open(Open::Programmatic {
                                    return_focus: self.focus,
                                });
                                if self
                                    .layer
                                    .request_close(&token, request, |_| true)
                                    .is_none()
                                {
                                    self.stale += 1;
                                }
                            }
                        }
                    } else if control == n(6) {
                        if let Some(o) = self.layer.open(
                            n(20),
                            Open::Trigger(control),
                            self.viewport,
                            vec![n(21), n(22)],
                            |_| true,
                        ) {
                            self.focus = Some(o.focus);
                        }
                    } else if control == n(7) {
                        self.layer.stack_mut().push(OverlayEntry {
                            node: n(30),
                            rect: Rect::new(Point::ZERO, Size::new(30.0, 4.0)),
                            owned: vec![n(31)],
                            trigger: Some(control),
                            modal: true,
                            dismiss: DismissOn::modal(),
                        });
                        self.focus = Some(n(31));
                    }
                    return false;
                }
                // Host/fixture shortcuts only accept fresh unmodified presses.
                let reverse = matches!(key.code, KeyCode::BackTab | KeyCode::Tab)
                    && key.modifiers == KeyModifiers::SHIFT;
                if key.kind != KeyEventKind::Press || (!key.modifiers.is_empty() && !reverse) {
                    return false;
                }
                if result.target == Some(n(30)) {
                    match key.code {
                        KeyCode::Esc => {
                            self.focus =
                                self.layer.stack_mut().remove(n(30)).and_then(|e| e.trigger);
                            self.refresh(); // Never deliver this Escape to exposed parent.
                        }
                        KeyCode::Enter => self.foreign_actions += 1,
                        KeyCode::Char('u') => {
                            if let Some(c) = self.layer.unmount(n(10), |_| true) {
                                self.closed(c);
                            }
                        }
                        KeyCode::Char('q') => return true,
                        _ => {}
                    }
                    return false;
                }
                if result.consumed {
                    match key.code {
                        KeyCode::Char('d') => self.disabled = !self.disabled,
                        KeyCode::Char('v') => self.removed = !self.removed,
                        KeyCode::Char('e') => self.empty = !self.empty,
                        KeyCode::Char('x') => self.consume_escape = true,
                        KeyCode::Char('p') => {
                            if let Some(token) =
                                result.target.and_then(|id| self.layer.generation(id))
                            {
                                if let Some(c) =
                                    self.layer
                                        .request_close(&token, Request::Programmatic, |id| {
                                            id != n(9) || (!disabled && !removed)
                                        })
                                {
                                    self.closed(c);
                                }
                            }
                        }
                        // Process-level exit belongs to the host, also in a modal.
                        KeyCode::Char('q') => return true,
                        _ => {}
                    }
                    self.refresh();
                    return false;
                }
                match key.code {
                    KeyCode::Char('q') => return true,
                    KeyCode::Char('d') => self.disabled = !self.disabled,
                    KeyCode::Char('v') => self.removed = !self.removed,
                    KeyCode::Char('o') => self.open(Open::Programmatic {
                        return_focus: self.focus,
                    }),
                    KeyCode::Enter | KeyCode::Char(' ') if self.focus == Some(n(9)) => {
                        self.open(Open::Trigger(n(9)))
                    }
                    KeyCode::Tab | KeyCode::BackTab => {
                        let stops = if self.disabled || self.removed {
                            vec![n(8), n(11)]
                        } else {
                            vec![n(8), n(9), n(11)]
                        };
                        let i = self
                            .focus
                            .and_then(|n| stops.iter().position(|id| *id == n));
                        let next = if key.code == KeyCode::BackTab || reverse {
                            i.map(|i| (i + stops.len() - 1) % stops.len())
                                .unwrap_or(stops.len() - 1)
                        } else {
                            i.map(|i| (i + 1) % stops.len()).unwrap_or(0)
                        };
                        self.focus = Some(stops[next]);
                    }
                    _ => {}
                }
            }
            _ => {}
        }
        false
    }

    pub fn shutdown(&mut self) -> usize {
        let events = self
            .layer
            .shutdown(|id| id != n(9) || (!self.disabled && !self.removed));
        let count = events.len();
        for (_, c) in events {
            self.closed(c);
        }
        // This fixture owns the foreign overlay too, separately from Dialog.
        self.layer.stack_mut().remove(n(30));
        count
    }

    pub fn paint(&self, out: &mut impl Write) -> io::Result<()> {
        queue!(out, Clear(ClearType::All))?;
        let host = match self.layer.stack().top_node() {
            Some(id) if id == n(30) => "foreign",
            Some(_) => "dialog",
            _ if self.focus == Some(n(8)) => "before",
            _ if self.focus == Some(n(9)) => "trigger",
            _ if self.focus == Some(n(11)) => "after",
            _ => "none",
        };
        let status = format!(
            "Host:{host} Opens:{} Actions:{} Closed:{} Last:{}",
            self.opens, self.actions, self.closes, self.last
        );
        let info = format!(
            "Disabled:{} Removed:{} Active:{} Edits:{} Stale:{} Foreign:{}",
            self.disabled, self.removed, self.active, self.edits, self.stale, self.foreign_actions
        );
        for (row, line) in [
            (0, status.as_str()),
            (1, info.as_str()),
            (
                10,
                "Tab/Shift+Tab; Enter/Space activate; Escape dismiss; Q quit",
            ),
            (
                11,
                "O host open; D disable opener; V remove; E empty; X editor Esc; P close",
            ),
        ] {
            if row < self.viewport.1 && self.viewport.0 > 1 {
                queue!(
                    out,
                    MoveTo(0, row),
                    Print(&line[..line.len().min(usize::from(self.viewport.0 - 1))])
                )?;
            }
        }
        if !self.enough() {
            if self.viewport.0 > 1 && self.viewport.1 > 2 {
                let text = "Need 64x12";
                queue!(
                    out,
                    MoveTo(0, 2),
                    Print(&text[..text.len().min(usize::from(self.viewport.0 - 1))])
                )?;
            }
        } else if self.layer.stack().top_node() == Some(n(30)) {
            queue!(
                out,
                MoveTo(0, 3),
                Print("FOREIGN: Enter action; Esc uncover; U unmount covered Dialog")
            )?;
        } else {
            let mut lines = vec!["Generic settings Dialog".to_owned()];
            if self.layer.stack().top_node() == Some(n(20)) {
                lines = vec![
                    "Nested Dialog".to_owned(),
                    format!(
                        "{} Child edit",
                        if self.layer.focus() == Some(n(21)) {
                            ">"
                        } else {
                            " "
                        }
                    ),
                    format!(
                        "{} Child close",
                        if self.layer.focus() == Some(n(22)) {
                            ">"
                        } else {
                            " "
                        }
                    ),
                ];
            } else if self.empty {
                lines.push("> Panel (empty)".into());
            } else {
                for (id, label) in CONTROLS {
                    lines.push(format!(
                        "{} {label}",
                        if self.layer.focus() == Some(n(id)) {
                            ">"
                        } else {
                            " "
                        }
                    ));
                }
            }
            self.layer
                .paint(out, &lines.iter().map(String::as_str).collect::<Vec<_>>())?;
        }
        out.flush()
    }
}
