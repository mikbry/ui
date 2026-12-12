//! Application-owned projection, not a builtin or a replacement for MenuList.
//! Keys reach the shared binding before background controls. Callbacks enqueue
//! actions only; the host drains them after model/stack cleanup and focus return.
use crossterm::{
    cursor::MoveTo,
    event::{Event, KeyCode, KeyEvent, KeyEventKind, KeyModifiers},
    queue,
    style::Print,
    terminal::{Clear, ClearType},
};
use mikui_console::overlay::to_core_key;
use mikui_core::{
    geometry::{Point, Rect, Size},
    headless::{Dropdown, Focusable},
    overlay::{
        place_anchored, Anchor, DismissOn, OverlayBinding, OverlayEntry, OverlayStack, Side,
    },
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
const MIN_COLUMNS: u16 = 28;
const MIN_ROWS: u16 = 9;

pub(super) struct Recipe {
    model: Dropdown,
    stack: OverlayStack,
    binding: OverlayBinding,
    pending: Rc<RefCell<Vec<usize>>>,
    focus: Option<NodeId>,
    size: (u16, u16),
    disabled: bool,
    actions: usize,
    last: Option<usize>,
}

impl Recipe {
    pub(super) fn new() -> Self {
        let pending = Rc::new(RefCell::new(Vec::new()));
        let callbacks = pending.clone();
        Self {
            model: Dropdown::builder()
                .item("Duplicate")
                .item_disabled("Delete (disabled)")
                .item("Reopen")
                .on_select(move |index| callbacks.borrow_mut().push(index))
                .build(),
            stack: OverlayStack::new(),
            binding: OverlayBinding::new(node(PANEL), node(TRIGGER)),
            pending,
            focus: Some(node(BEFORE)),
            size: (0, 0),
            disabled: false,
            actions: 0,
            last: None,
        }
    }

    fn available(&self) -> bool {
        self.size.0 >= MIN_COLUMNS && self.size.1 >= MIN_ROWS
    }

    fn panel(&self) -> Rect {
        // Leave the last terminal column unused to prevent automatic wrap.
        // Anchor near the bottom/right to exercise shared flip + clamp.
        let (columns, rows) = self.size;
        place_anchored(
            Anchor::Element(Rect::new(
                Point::new(f32::from(columns - 14), f32::from(rows - 3)),
                Size::new(12.0, 1.0),
            )),
            Size::new(24.0, 3.0),
            Side::Bottom,
            0.0,
            Size::new(f32::from(columns - 1), f32::from(rows)),
        )
    }

    pub(super) fn resize(&mut self, columns: u16, rows: u16) {
        self.size = (columns, rows);
        if !self.available() {
            self.close();
        } else if self.model.is_open() && self.stack.top_node() == Some(node(PANEL)) {
            self.stack.set_top_rect(self.panel());
        }
    }

    fn open(&mut self) {
        if !self.available() {
            return;
        }
        if self.model.is_open() {
            // A refresh is the same life, with the original return identity.
            if self.stack.top_node() == Some(node(PANEL)) {
                self.stack.set_top_rect(self.panel());
            }
            return;
        }
        self.model.open();
        self.model.focus();
        // `trigger` is the established overlay return destination: for a
        // host-driven open, preserve the actual prior host focus (or None).
        self.stack.push(OverlayEntry {
            node: node(PANEL),
            rect: self.panel(),
            owned: vec![node(10), node(12)],
            dismiss: DismissOn::popover(),
            modal: false,
            trigger: self.focus,
        });
        self.focus = self
            .model
            .selected_index()
            .map(|index| node(10 + index as u32));
    }

    pub(super) fn close(&mut self) {
        let was_top = self.stack.top_node() == Some(node(PANEL));
        self.model.close();
        self.model.blur();
        if let Some(entry) = self.stack.remove(node(PANEL)) {
            if was_top {
                self.focus = entry.trigger;
            }
        }
        self.pending.borrow_mut().clear();
    }

    fn tab(&mut self, backward: bool) {
        let current = self.focus.map(|id| id.index()).unwrap_or(BEFORE);
        let next = if backward {
            if current <= BEFORE {
                AFTER
            } else {
                current - 1
            }
        } else if current >= AFTER {
            BEFORE
        } else {
            current + 1
        };
        self.focus = Some(node(next));
    }

    fn key(&mut self, event: KeyEvent) -> bool {
        // The example accepts fresh presses only. Terminal autorepeat has no
        // portable physical identity/release pairing; never treat it as action.
        if event.kind != KeyEventKind::Press {
            return false;
        }
        let backward = event.code == KeyCode::BackTab
            || (event.code == KeyCode::Tab && event.modifiers == KeyModifiers::SHIFT);
        let tab = matches!(event.code, KeyCode::Tab | KeyCode::BackTab)
            && (event.modifiers.is_empty() || event.modifiers == KeyModifiers::SHIFT);
        if !event.modifiers.is_empty() && !tab {
            return false;
        }
        if self.model.is_open() {
            if self.stack.top_node() != Some(node(PANEL)) {
                return false;
            }
            let Some(key) = to_core_key(event.code) else {
                return false;
            };
            let outcome = self
                .binding
                .handle_key(&mut self.stack, &mut self.model, key);
            if self.model.is_open() {
                self.focus = self
                    .model
                    .selected_index()
                    .map(|index| node(10 + index as u32));
            } else {
                self.model.blur();
                self.focus = outcome.refocus;
            }
            // Take the queue before invoking host code. Reopen runs only after
            // the old overlay was removed, without a model/queue borrow held.
            let actions = std::mem::take(&mut *self.pending.borrow_mut());
            for index in actions {
                self.actions += 1;
                self.last = Some(index);
                if index == 2 {
                    self.open();
                }
            }
            if outcome.consumed {
                return false;
            }
        }
        if tab {
            self.tab(backward);
            return false;
        }
        match event.code {
            KeyCode::Char('q') => return true,
            KeyCode::Char('d') => self.disabled = !self.disabled,
            KeyCode::Char('o') => self.open(),
            KeyCode::Enter | KeyCode::Char(' ')
                if self.focus == Some(node(TRIGGER)) && !self.disabled =>
            {
                self.open()
            }
            _ => {}
        }
        false
    }

    /// `true` requests host shutdown. Resize and focus notifications use the
    /// same owner path as keys; focus gain never opens or activates anything.
    pub(super) fn event(&mut self, event: Event) -> bool {
        match event {
            Event::Key(key) => return self.key(key),
            Event::Resize(columns, rows) => self.resize(columns, rows),
            Event::FocusLost => {
                if self.stack.top_node() == Some(node(PANEL))
                    && self.stack.focus_loss_dismisses(None)
                {
                    self.close();
                }
                self.focus = None;
            }
            _ => {}
        }
        false
    }

    pub(super) fn paint(&self, output: &mut impl Write) -> io::Result<()> {
        queue!(output, Clear(ClearType::All))?;
        let focus = match self.focus.map(|id| id.index()) {
            Some(BEFORE) => "before",
            Some(TRIGGER) => "trigger",
            Some(AFTER) => "after",
            Some(_) => "menu",
            None => "none",
        };
        self.line(
            output,
            0,
            0,
            "Dropdown | Tab Enter/Space O:open D:disable Q:quit",
        )?;
        self.line(
            output,
            0,
            1,
            &format!("Host:{focus} Actions:{} Last:{:?}", self.actions, self.last),
        )?;
        self.line(output, 0, 2, &format!("Trigger disabled:{}", self.disabled))?;
        if self.available() {
            self.line(output, self.size.0 - 14, self.size.1 - 3, "[ Actions ]")?;
        } else {
            self.line(output, 0, 3, "Need 28x9; menu suspended")?;
        }
        if let Some(rect) = self
            .stack
            .top_rect()
            .filter(|_| self.stack.top_node() == Some(node(PANEL)))
        {
            for (index, item) in self.model.items().iter().enumerate() {
                let marker = if self.model.is_selected(index) {
                    "> "
                } else {
                    "  "
                };
                let mut text = format!("{marker}{}", item.label());
                text.truncate(24);
                text.push_str(&" ".repeat(24 - text.len()));
                self.line(
                    output,
                    rect.origin.x as u16,
                    rect.origin.y as u16 + index as u16,
                    &text,
                )?;
            }
        }
        output.flush()
    }

    // This bounded recipe has static ASCII labels only. Reserve the final
    // column even for host status, including zero/one-cell terminal sizes.
    fn line(&self, output: &mut impl Write, x: u16, y: u16, text: &str) -> io::Result<()> {
        let width = self.size.0.saturating_sub(1).saturating_sub(x) as usize;
        if width > 0 && y < self.size.1 {
            queue!(output, MoveTo(x, y), Print(&text[..text.len().min(width)]))?;
        }
        Ok(())
    }
}

#[cfg(test)]
#[path = "tests.rs"]
mod tests;
