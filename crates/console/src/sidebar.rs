//! Responsive terminal projection of the shared [`Sidebar`] state.
//!
//! The host owns the terminal, the surrounding content, and controller bindings.
//! Refresh on resize and paint the host content before painting the Sidebar.
//! While the narrow panel is open, route input to its scope before the background.

use std::io::{self, Write};

use crossterm::{
    cursor::MoveTo,
    event::{KeyCode, KeyEvent, KeyEventKind, KeyModifiers},
    queue,
    style::Print,
};
use mikui_core::{
    headless::{Sidebar, SidebarMode, SidebarSide},
    input::{NavigationDelegate, NavigationIntent, Routed},
};
use mikui_runtime::NodeId;

use crate::components::sanitize_cell_text;
use crate::terminal_text::fit_to_width;

const DESKTOP_COLUMNS: u16 = 56;
const PANEL_COLUMNS: u16 = 24;

/// One caller-owned navigation destination. IDs must be unique within the Sidebar.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SidebarItem {
    pub id: NodeId,
    pub label: String,
    pub disabled: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SidebarFocus {
    Trigger,
    Item(NodeId),
}

/// Bounds in terminal cells for painting the host content.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SidebarArea {
    pub column: u16,
    pub row: u16,
    pub width: u16,
    pub height: u16,
}

pub struct ConsoleSidebar {
    model: Sidebar,
    items: Vec<SidebarItem>,
    focus: Option<SidebarFocus>,
    viewport: Option<(u16, u16)>,
    on_activate: Option<Box<dyn FnMut(NodeId)>>,
}

impl ConsoleSidebar {
    pub fn new(model: Sidebar, items: Vec<SidebarItem>) -> Self {
        Self {
            model,
            items,
            focus: None,
            viewport: None,
            on_activate: None,
        }
    }

    pub fn on_activate(mut self, callback: impl FnMut(NodeId) + 'static) -> Self {
        self.on_activate = Some(Box::new(callback));
        self
    }

    pub fn model(&self) -> &Sidebar {
        &self.model
    }

    /// Replace the displayed destinations. A live focused ID survives reordering.
    pub fn set_items(&mut self, items: Vec<SidebarItem>) {
        self.items = items;
        self.repair_focus();
    }

    /// Below 56 columns the Sidebar uses its independent narrow expansion state.
    /// Below 12 columns or 3 rows, release focus and suspend painting and input.
    /// The last terminal column and row are reserved to avoid wrap and scroll.
    pub fn refresh(&mut self, columns: u16, rows: u16) {
        let was_modal = self.is_modal();
        if columns < 12 || rows < 3 {
            self.suspend();
            return;
        }
        self.viewport = Some((columns - 1, rows - 1));
        self.model.set_mode(if columns < DESKTOP_COLUMNS {
            SidebarMode::Mobile
        } else {
            SidebarMode::Desktop
        });
        self.reconcile_presentation(was_modal);
    }

    /// Release focus when the host hides or unmounts the surface.
    pub fn suspend(&mut self) {
        self.viewport = None;
        self.focus = None;
    }

    pub fn is_modal(&self) -> bool {
        self.viewport.is_some() && self.model.mode() == SidebarMode::Mobile && self.model.is_open()
    }

    pub fn set_open(&mut self, open: bool) {
        let was_modal = self.is_modal();
        self.model.set_open(open);
        self.reconcile_presentation(was_modal);
    }

    fn reconcile_presentation(&mut self, was_modal: bool) {
        if self.is_modal() && !was_modal && !matches!(self.focus, Some(SidebarFocus::Item(_))) {
            let first = self.destinations().next();
            self.focus = first.or(Some(SidebarFocus::Trigger));
        }
        self.repair_focus();
    }

    fn repair_focus(&mut self) {
        if let Some(SidebarFocus::Item(id)) = self.focus {
            if !self.model.is_open()
                || !self
                    .items
                    .iter()
                    .any(|item| item.id == id && !item.disabled)
            {
                self.focus = Some(SidebarFocus::Trigger);
            }
        }
    }

    pub fn focus(&self) -> Option<SidebarFocus> {
        self.focus
    }

    pub fn blur(&mut self) {
        self.focus = None;
    }

    /// Enter from a surrounding host control in forward or reverse order.
    pub fn focus_edge(&mut self, backwards: bool) -> bool {
        if self.viewport.is_none() {
            return false;
        }
        self.focus = if backwards {
            self.destinations()
                .next_back()
                .or(Some(SidebarFocus::Trigger))
        } else {
            Some(SidebarFocus::Trigger)
        };
        true
    }

    fn destinations(&self) -> impl DoubleEndedIterator<Item = SidebarFocus> + '_ {
        self.items
            .iter()
            .filter(|item| self.model.is_open() && !item.disabled)
            .map(|item| SidebarFocus::Item(item.id))
    }

    fn step(&mut self, forward: bool) -> Routed {
        let trigger = std::iter::once(SidebarFocus::Trigger);
        let after_current = |target: &SidebarFocus| Some(*target) != self.focus;
        let next = if forward {
            trigger
                .chain(self.destinations())
                .skip_while(after_current)
                .nth(1)
        } else {
            self.destinations()
                .rev()
                .chain(trigger)
                .skip_while(after_current)
                .nth(1)
        };
        self.focus = next;
        if self.focus.is_none() && self.is_modal() {
            self.focus_edge(!forward);
        }
        Routed::from_consumed(self.focus.is_some())
    }

    /// Route keyboard and controller input through the same focus order.
    /// Modified keys and releases never act. Confirm and Back only act on press.
    pub fn key(&mut self, key: KeyEvent) -> Routed {
        let ignored = Routed::from_consumed(self.is_modal());
        if key.kind == KeyEventKind::Release {
            return ignored;
        }
        let intent = match (key.code, key.modifiers) {
            (KeyCode::Tab | KeyCode::Down, KeyModifiers::NONE) => NavigationIntent::Next,
            (KeyCode::BackTab, KeyModifiers::NONE | KeyModifiers::SHIFT)
            | (KeyCode::Tab, KeyModifiers::SHIFT)
            | (KeyCode::Up, KeyModifiers::NONE) => NavigationIntent::Previous,
            (KeyCode::Enter | KeyCode::Char(' '), KeyModifiers::NONE)
                if key.kind == KeyEventKind::Press =>
            {
                NavigationIntent::Activate
            }
            (KeyCode::Esc, KeyModifiers::NONE) if key.kind == KeyEventKind::Press => {
                NavigationIntent::Back
            }
            _ => return ignored,
        };
        self.navigate(intent)
    }

    /// Main content reclaims the panel width when collapsed. In narrow mode
    /// it keeps its full bounds underneath the panel, even when occluded.
    pub fn main_area(&self) -> Option<SidebarArea> {
        let (width, height) = self.viewport?;
        let docked = self.model.mode() == SidebarMode::Desktop && self.model.is_open();
        Some(SidebarArea {
            column: if docked && self.model.panel_side() == SidebarSide::Left {
                PANEL_COLUMNS
            } else {
                0
            },
            row: 1,
            width: if docked { width - PANEL_COLUMNS } else { width },
            height: height - 1,
        })
    }

    /// Paint only the Sidebar chrome and visible destinations. The host clears
    /// stale bounds and flushes the frame. Labels are clipped to whole graphemes.
    pub fn paint(&self, output: &mut impl Write) -> io::Result<()> {
        let Some((columns, rows)) = self.viewport else {
            return Ok(());
        };
        let width = if self.is_modal() {
            columns
        } else {
            columns.min(PANEL_COLUMNS)
        };
        let column = match self.model.panel_side() {
            SidebarSide::Left => 0,
            SidebarSide::Right => columns - width,
        };
        let trigger = match (self.model.is_open(), width >= 14) {
            (true, true) => "Hide Sidebar",
            (false, true) => "Show Sidebar",
            (true, false) => "Hide nav",
            (false, false) => "Show nav",
        };
        self.paint_line(output, column, 0, width, SidebarFocus::Trigger, trigger)?;
        if !self.model.is_open() {
            return Ok(());
        }
        let capacity = usize::from(rows - 1);
        let start = match self.focus {
            Some(SidebarFocus::Item(id)) => self
                .items
                .iter()
                .position(|item| item.id == id)
                .map_or(0, |index| (index + 1).saturating_sub(capacity)),
            _ => 0,
        };
        for (row, index) in (1..rows).zip(start..) {
            if let Some(item) = self.items.get(index) {
                let label = if item.disabled {
                    format!("[disabled] {}", item.label)
                } else {
                    item.label.clone()
                };
                self.paint_line(
                    output,
                    column,
                    row,
                    width,
                    SidebarFocus::Item(item.id),
                    &label,
                )?;
            } else {
                queue!(
                    output,
                    MoveTo(column, row),
                    Print(" ".repeat(usize::from(width)))
                )?;
            }
        }
        Ok(())
    }

    fn paint_line(
        &self,
        output: &mut impl Write,
        column: u16,
        row: u16,
        width: u16,
        target: SidebarFocus,
        label: &str,
    ) -> io::Result<()> {
        let marker = if self.focus == Some(target) { ">" } else { " " };
        let text = format!("{marker} {}", sanitize_cell_text(label));
        queue!(
            output,
            MoveTo(column, row),
            Print(fit_to_width(&text, usize::from(width)))
        )
    }
}

impl NavigationDelegate for ConsoleSidebar {
    fn navigate(&mut self, intent: NavigationIntent) -> Routed {
        let Some(focus) = self.focus else {
            return Routed::from_consumed(self.is_modal());
        };
        match intent {
            NavigationIntent::Next => return self.step(true),
            NavigationIntent::Previous => return self.step(false),
            NavigationIntent::Back if self.model.is_open() => self.set_open(false),
            NavigationIntent::Back => return Routed::Ignored,
            NavigationIntent::Activate => match focus {
                SidebarFocus::Trigger => self.set_open(!self.model.is_open()),
                SidebarFocus::Item(id) => {
                    if self.is_modal() {
                        self.set_open(false);
                    }
                    if let Some(callback) = &mut self.on_activate {
                        callback(id);
                    }
                }
            },
        }
        Routed::Consumed
    }
}
