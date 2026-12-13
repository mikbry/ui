//! Bounded keyboard Console Drawer over the shared Drawer lifecycle.
//!
//! Like Console Sheet, geometry/extent use terminal cells and painting writes
//! only the panel. The host owns the shared stack, live eligibility, background
//! redraw, named controls and application actions. There is no mouse capture,
//! outside-press routing, drag sampling, animation or retained-tree integration.
//! Call Unmount before dropping an open owner; Drop cannot borrow the stack.
use std::io::{self, Write};

use crossterm::{
    cursor::MoveTo,
    event::{KeyCode, KeyEvent, KeyEventKind, KeyModifiers},
    queue,
    style::Print,
};
use mikui_core::{
    geometry::{Point, Rect, Size},
    headless::{DialogCloseRequest, DialogClosed, DialogOpenReason, DialogOpened, Drawer},
    overlay::{OverlayStack, Side},
};
use mikui_runtime::NodeId;
use unicode_segmentation::UnicodeSegmentation;
use unicode_width::UnicodeWidthStr;

#[derive(Debug, Default, PartialEq, Eq)]
pub struct DrawerConsoleKeyOutcome {
    /// All input belongs to the top open panel, including ignored keys.
    pub consumed: bool,
    /// Ordinary owned-control activation; the host assigns Close/Save meaning.
    /// Apply synchronously in this life, before tree/stack mutation. Never queue
    /// across resize, coverage changes, unmount or close/reopen.
    pub activate: Option<NodeId>,
    /// Escape committed a close. Apply refocus before any host callback/reentry.
    pub closed: Option<DialogClosed>,
}

/// One uniquely identified mounted panel. Eligibility has the shared Dialog
/// meaning: exact identity, mounted, visible, enabled, focusable and not inert.
/// The panel itself must be programmatically focusable for empty content.
pub struct ConsoleDrawer {
    panel: NodeId,
    model: Drawer,
    focus: Option<NodeId>,
    // Classic protocols omit releases; a fixed transition-key set cannot grow
    // with typed content. No delayed action is retained here.
    tails: [bool; 3],
}

impl ConsoleDrawer {
    pub fn new(panel: NodeId) -> Self {
        Self {
            panel,
            model: Drawer::new(panel),
            focus: None,
            tails: [false; 3],
        }
    }

    /// Configure before opening, or refresh before accepting further input.
    pub fn side(mut self, side: Side) -> Self {
        self.model = self.model.side(side);
        self
    }

    /// Extent is in terminal cells. Invalid values retain Sheet's prior extent.
    pub fn extent(mut self, extent: f32) -> Self {
        self.model = self.model.extent(extent);
        self
    }

    pub fn is_open(&self) -> bool {
        self.model.is_open()
    }

    /// Logical panel cursor; a covered panel must not move terminal focus.
    pub fn focus(&self) -> Option<NodeId> {
        self.focus
    }

    pub fn is_topmost(&self, stack: &OverlayStack) -> bool {
        self.is_open() && stack.top_node() == Some(self.panel)
    }

    pub fn open(
        &mut self,
        stack: &mut OverlayStack,
        dimensions: (u16, u16),
        reason: DialogOpenReason,
        owned: Vec<NodeId>,
        eligible: impl Fn(NodeId) -> bool,
    ) -> Option<DialogOpened> {
        let opened = self
            .model
            .open(stack, reason, viewport(dimensions), owned, eligible)?;
        self.focus = Some(opened.focus);
        Some(opened)
    }

    /// Refresh the same life without changing the opener or stack order. Repair
    /// vanished/disabled cursor ownership. Invalid/zero bounds leave the prior
    /// entry intact, as in the shared lifecycle: the host must Unmount if its
    /// surface no longer exists, and must not paint/input against stale bounds.
    pub fn refresh(
        &mut self,
        stack: &mut OverlayStack,
        dimensions: (u16, u16),
        owned: Vec<NodeId>,
        eligible: impl Fn(NodeId) -> bool,
    ) -> bool {
        let live: Vec<_> = owned.into_iter().filter(|id| eligible(*id)).collect();
        if !self
            .model
            .refresh(stack, viewport(dimensions), live.clone(), &eligible)
        {
            return false;
        }
        self.repair_focus(&live);
        true
    }

    pub fn close(
        &mut self,
        stack: &mut OverlayStack,
        request: DialogCloseRequest,
        eligible: impl Fn(NodeId) -> bool,
    ) -> Option<DialogClosed> {
        let closed = self.model.close(stack, request, eligible)?;
        self.focus = None;
        Some(closed)
    }

    /// Fresh unmodified Enter/Space activate an eligible owned control only.
    /// Tab/Shift+Tab wrap; Escape uses shared dismissal. Explicit repeat and
    /// release events cannot act. Route here before background controls even
    /// while closed to drain Escape/Enter/Space tails across a transition.
    /// Classic terminals provide independent presses without reliable key-up;
    /// physical held-key suppression cannot be promised on those protocols.
    pub fn key(
        &mut self,
        stack: &mut OverlayStack,
        key: KeyEvent,
        eligible: impl Fn(NodeId) -> bool,
    ) -> DrawerConsoleKeyOutcome {
        let tail = match key.code {
            KeyCode::Esc => Some(0),
            KeyCode::Enter => Some(1),
            KeyCode::Char(' ') => Some(2),
            _ => None,
        };
        if let Some(index) = tail {
            if key.kind == KeyEventKind::Press {
                self.tails[index] = false;
            } else if self.tails[index] {
                if key.kind == KeyEventKind::Release {
                    self.tails[index] = false;
                }
                return DrawerConsoleKeyOutcome {
                    consumed: true,
                    ..Default::default()
                };
            }
        }
        if !self.is_topmost(stack) {
            return DrawerConsoleKeyOutcome::default();
        }
        let mut outcome = DrawerConsoleKeyOutcome {
            consumed: true,
            ..Default::default()
        };
        let live: Vec<_> = stack
            .top_owned()
            .iter()
            .copied()
            .filter(|id| eligible(*id))
            .collect();
        self.repair_focus(&live);
        if key.kind != KeyEventKind::Press {
            return outcome;
        }
        let tab = matches!(key.code, KeyCode::Tab | KeyCode::BackTab)
            && (key.modifiers.is_empty() || key.modifiers == KeyModifiers::SHIFT);
        if tab {
            if !live.is_empty() {
                let current = live
                    .iter()
                    .position(|id| Some(*id) == self.focus)
                    .unwrap_or(0);
                let backward = key.code == KeyCode::BackTab || key.modifiers == KeyModifiers::SHIFT;
                let next = if backward {
                    (current + live.len() - 1) % live.len()
                } else {
                    (current + 1) % live.len()
                };
                self.focus = Some(live[next]);
            }
        } else if key.modifiers.is_empty() {
            if let Some(index) = tail {
                self.tails[index] = true;
            }
            match key.code {
                KeyCode::Esc => {
                    outcome.closed = self.close(stack, DialogCloseRequest::Escape, eligible)
                }
                KeyCode::Enter | KeyCode::Char(' ') => {
                    outcome.activate = self.focus.filter(|id| live.contains(id));
                }
                _ => {}
            }
        }
        outcome
    }

    fn repair_focus(&mut self, live: &[NodeId]) {
        if !self.focus.is_some_and(|id| live.contains(&id)) {
            self.focus = Some(live.first().copied().unwrap_or(self.panel));
        }
    }

    /// Paint only the top panel using Console Sheet's grapheme/cell clipping
    /// convention. Content labels/editor and terminal mode belong to the host.
    /// Refresh bounds before painting after resize. This does not flush output.
    pub fn paint(
        &self,
        stack: &OverlayStack,
        output: &mut impl Write,
        lines: &[&str],
    ) -> io::Result<()> {
        if !self.is_topmost(stack) {
            return Ok(());
        }
        let panel = stack.top_rect().expect("topmost panel has geometry");
        let width = panel.size.width.floor() as usize;
        if width == 0 {
            return Ok(());
        }
        for row in 0..panel.size.height.floor() as usize {
            let mut cells = 0;
            let mut text = String::new();
            for cluster in lines.get(row).copied().unwrap_or("").graphemes(true) {
                if cluster.chars().any(char::is_control) {
                    continue;
                }
                let next = UnicodeWidthStr::width(cluster);
                if cells + next > width {
                    break;
                }
                cells += next;
                text.push_str(cluster);
            }
            text.push_str(&" ".repeat(width - cells));
            queue!(
                output,
                MoveTo(
                    panel.origin.x.ceil() as u16,
                    panel.origin.y.ceil() as u16 + row as u16
                ),
                Print(text)
            )?;
        }
        Ok(())
    }
}

fn viewport((columns, rows): (u16, u16)) -> Rect {
    Rect::new(Point::ZERO, Size::new(columns as f32, rows as f32))
}
