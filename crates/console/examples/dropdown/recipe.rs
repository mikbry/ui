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
    headless::{Dropdown, Focusable, MenuList, MenuListItem},
    input::Key,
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
const ROOT_ROWS: u32 = 10;
const VIEW_ROWS: u32 = 20;
const PANEL_WIDTH: u16 = 20;
const MIN_COLUMNS: u16 = 28;
const MIN_ROWS: u16 = 9;
// Both panels, a gap between them, and one unused terminal column.
const SIDE_BY_SIDE_COLUMNS: u16 = 2 * PANEL_WIDTH + 2;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Action {
    Root(usize),
    View(usize),
}

pub(super) struct Recipe {
    model: Dropdown,
    stack: OverlayStack,
    binding: OverlayBinding,
    pending: Rc<RefCell<Vec<Action>>>,
    focus: Option<NodeId>,
    size: (u16, u16),
    disabled: bool,
    actions: usize,
    last: Option<Action>,
}

impl Recipe {
    pub(super) fn new() -> Self {
        let pending = Rc::new(RefCell::new(Vec::new()));
        let root_actions = pending.clone();
        let view_actions = pending.clone();
        Self {
            model: Dropdown::builder()
                .item("Duplicate")
                .item_disabled("Delete (disabled)")
                .item("Reopen")
                .submenu(
                    "View",
                    MenuList::builder()
                        .item("Details")
                        .item_disabled("Preview (disabled)")
                        .item("Compact")
                        .on_select(move |index| view_actions.borrow_mut().push(Action::View(index)))
                        .build(),
                )
                .on_select(move |index| root_actions.borrow_mut().push(Action::Root(index)))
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

    fn trigger_row(&self) -> u16 {
        // Keep the root's rows clear of the three host header lines.
        (self.size.1 - 3).max(3 + self.model.len() as u16)
    }

    fn panel(&self) -> Rect {
        // Leave the last terminal column unused to prevent automatic wrap.
        // Anchor near the bottom/right to exercise shared flip + clamp.
        let (columns, rows) = self.size;
        place_anchored(
            Anchor::Element(Rect::new(
                Point::new(f32::from(columns - 14), f32::from(self.trigger_row())),
                Size::new(12.0, 1.0),
            )),
            Size::new(f32::from(PANEL_WIDTH), self.model.len() as f32),
            Side::Bottom,
            0.0,
            Size::new(f32::from(columns - 1), f32::from(rows)),
        )
    }

    fn submenu_panel(&self, root: Rect, owner: usize, menu: &MenuList) -> Rect {
        let anchor = Rect::new(
            Point::new(root.origin.x, root.origin.y + owner as f32),
            Size::new(root.size.width, 1.0),
        );
        place_anchored(
            Anchor::Element(anchor),
            Size::new(f32::from(PANEL_WIDTH), menu.len() as f32),
            Side::Right,
            1.0,
            Size::new(f32::from(self.size.0 - 1), f32::from(self.size.1)),
        )
    }

    fn sync_menu_focus(&mut self) {
        self.focus = if let Some(owner) = self.model.active_submenu() {
            self.model
                .submenu(owner)
                .and_then(MenuList::selected_index)
                .map(|index| node(VIEW_ROWS + index as u32))
        } else {
            self.model
                .selected_index()
                .map(|index| node(ROOT_ROWS + index as u32))
        };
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
            owned: vec![
                node(ROOT_ROWS),
                node(ROOT_ROWS + 2),
                node(ROOT_ROWS + 3),
                node(VIEW_ROWS),
                node(VIEW_ROWS + 2),
            ],
            dismiss: DismissOn::popover(),
            modal: false,
            trigger: self.focus,
        });
        self.sync_menu_focus();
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
            // While the child owns focus, let the shared model handle the
            // first Escape. The next Escape goes through stack dismissal.
            let outcome = if key == Key::Escape
                && self.model.active_submenu().is_some()
                && self.stack.escape_target() == Some(node(PANEL))
            {
                self.binding
                    .confirm_key(&mut self.stack, &mut self.model, key)
            } else {
                self.binding
                    .handle_key(&mut self.stack, &mut self.model, key)
            };
            if self.model.is_open() {
                self.sync_menu_focus();
            } else {
                self.model.blur();
                self.focus = outcome.refocus;
            }
            // Take the queue before invoking host code. Reopen runs only after
            // the old overlay was removed, without a model/queue borrow held.
            let actions = std::mem::take(&mut *self.pending.borrow_mut());
            for action in actions {
                self.actions += 1;
                self.last = Some(action);
                if action == Action::Root(2) {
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
            "Dropdown | Arrows Enter/Space Esc Tab | O:open D:disable Q:quit",
        )?;
        self.line(
            output,
            0,
            1,
            &format!("Host:{focus} Actions:{} Last:{:?}", self.actions, self.last),
        )?;
        self.line(output, 0, 2, &format!("Trigger disabled:{}", self.disabled))?;
        if self.available() {
            self.line(output, self.size.0 - 14, self.trigger_row(), "[ Actions ]")?;
        } else {
            self.line(
                output,
                0,
                3,
                &format!("Need {MIN_COLUMNS}x{MIN_ROWS}; menu suspended"),
            )?;
        }
        if let Some(rect) = self
            .stack
            .top_rect()
            .filter(|_| self.stack.top_node() == Some(node(PANEL)))
        {
            let owner = self.model.active_submenu();
            let compact = self.size.0 < SIDE_BY_SIDE_COLUMNS;
            if owner.is_none() || !compact {
                for (index, item) in self.model.items().iter().enumerate() {
                    self.menu_row(
                        output,
                        rect,
                        index,
                        item,
                        self.model.is_selected(index),
                        self.model.submenu(index).is_some(),
                    )?;
                }
            }
            if let Some(owner) = owner {
                let menu = self.model.submenu(owner).unwrap();
                let child = if compact {
                    self.line(
                        output,
                        rect.origin.x as u16,
                        rect.origin.y as u16,
                        self.model.items()[owner].label(),
                    )?;
                    Rect::new(
                        Point::new(rect.origin.x, rect.origin.y + 1.0),
                        Size::new(rect.size.width, menu.len() as f32),
                    )
                } else {
                    self.submenu_panel(rect, owner, menu)
                };
                for (index, item) in menu.items().iter().enumerate() {
                    self.menu_row(output, child, index, item, menu.is_selected(index), false)?;
                }
            }
        }
        output.flush()
    }

    fn menu_row(
        &self,
        output: &mut impl Write,
        panel: Rect,
        index: usize,
        item: &MenuListItem,
        selected: bool,
        branch: bool,
    ) -> io::Result<()> {
        let marker = if selected { "> " } else { "  " };
        let arrow = if branch { " >" } else { "" };
        let text = format!("{marker}{}{arrow}", item.label());
        self.line(
            output,
            panel.origin.x as u16,
            panel.origin.y as u16 + index as u16,
            &format!("{text:<width$}", width = panel.size.width as usize),
        )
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
