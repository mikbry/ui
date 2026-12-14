//! A floating viewport in the retained frame. The page keeps its selection.
use crate::renderer::{frame::StyledFrame, visible_spans};
use crate::terminal_text::column_width;
use crate::toast::{
    recover_selection, ConsoleToastStack, ToastId, ToastPlacement, ToastTarget, ToastViewport,
};
use crossterm::{
    event::{
        KeyCode, KeyEvent, KeyEventKind, KeyModifiers, MouseButton, MouseEvent, MouseEventKind,
    },
    style::{style, StyledContent, Stylize},
};
use mikui_runtime::{AppTree, NodeId};
use std::{cell::RefCell, rc::Rc, time::Instant};

#[derive(Default)]
pub(super) struct ToastOverlay {
    pub stack: Rc<RefCell<ConsoleToastStack>>,
    mount: Option<(NodeId, ToastPlacement)>,
    visible: Vec<ToastId>,
    selected: Option<ToastId>,
    pressed: Option<ToastTarget>,
    terminal_blurred: bool,
    controls: Vec<Control>,
    // Painted card backgrounds also obscure the host, including disabled controls.
    covered_rows: std::ops::Range<u16>,
    left: u16,
}

struct Control {
    row: u16,
    columns: std::ops::Range<u16>,
    target: ToastTarget,
}

impl ToastOverlay {
    pub fn mount(&mut self, tree: &AppTree, id: Option<NodeId>) {
        let mount = id.and_then(|id| Some((id, ToastViewport::placement(tree, id)?)));
        if self.mount != mount {
            self.suspend();
            self.mount = mount;
        }
    }

    pub fn expire(&mut self) -> bool {
        self.stack.borrow_mut().expire(Instant::now()) > 0
    }

    pub fn next_deadline(&self) -> Option<Instant> {
        self.stack.borrow().next_deadline()
    }

    pub fn has_controls(&self) -> bool {
        !self.controls.is_empty()
    }

    pub fn suspend(&mut self) {
        self.leave_browse();
        self.controls.clear();
        self.visible.clear();
    }

    pub fn held_press(&self) -> bool {
        self.pressed.is_some()
    }

    pub fn cancel_press(&mut self) {
        self.pressed = None;
    }

    pub fn mounted(&self) -> bool {
        self.mount.is_some()
    }

    pub fn browsing(&self) -> bool {
        self.selected.is_some()
    }

    pub fn set_focused(&mut self, focused: bool) {
        // An unsolicited blur must not opt an unrelated page into reporting.
        if !focused && !self.mounted() {
            return;
        }
        self.terminal_blurred = !focused;
        if !focused {
            self.leave_browse();
        }
    }

    pub fn needs_focus_events(&self) -> bool {
        // Keep listening for gain even if the viewport unmounts while blurred.
        self.mounted() || self.terminal_blurred
    }

    fn leave_browse(&mut self) {
        self.selected = None;
        self.pressed = None;
    }

    pub fn resized(&mut self) {
        self.pressed = None;
        self.controls.clear();
        // A clipped selection must leave browsing, even if another row fits.
        self.visible.clear();
    }

    pub fn paint(&mut self, frame: &mut StyledFrame, (columns, rows): (u16, u16)) {
        self.controls.clear();
        let Some((_, placement)) = self.mount else {
            return;
        };
        let stack = self.stack.borrow();
        // A full control strip needs 26 cells. Leave horizontal gutters,
        // the final terminal row and one extra line for the host.
        let budget = if columns >= 28 && rows >= 4 {
            rows - 2
        } else {
            0
        };
        let visible: Vec<_> = stack.visible(budget).map(|t| t.id).collect();
        self.selected = recover_selection(self.selected, &self.visible, &visible);
        self.visible = visible;
        if self.visible.is_empty() {
            self.pressed = None;
            return;
        }

        let width = (columns - 2).min(40);
        let x = columns - 1 - width;
        let bottom = placement == ToastPlacement::BottomRight;
        let mut y = if bottom { rows - 1 } else { 0 };
        for toast in stack.visible(budget) {
            let height = if toast.minimised { 1 } else { 2 };
            if bottom {
                y -= height;
            }
            let marker = if self.selected == Some(toast.id) {
                ">"
            } else {
                " "
            };
            let title = format!("{marker} {:?} {}", toast.variant, toast.message);
            let mut line = prefix(&frame.rows[y as usize], x);
            let control_row = y + height - 1;
            let compact = toast.minimised;
            // Three compact controls, each three ASCII cells and a gap.
            let title_width = if compact { width - 12 } else { width };
            let title = if self.selected == Some(toast.id) {
                title.reverse()
            } else {
                title.bold()
            };
            line.extend(prefix(&[title], title_width));
            if !compact {
                frame.rows[y as usize] = line;
                line = prefix(&frame.rows[control_row as usize], x);
            }

            let mut col = if compact { x + title_width } else { x };
            let labels = match (compact, toast.read) {
                (false, false) => ["R Read", "M Compact", "X Dismiss"],
                (false, true) => [" read ", "M Compact", "X Dismiss"],
                (true, false) => ["[R]", "[M]", "[X]"],
                (true, true) => [" - ", "[M]", "[X]"],
            };
            let targets = [
                (!toast.read).then_some(ToastTarget::MarkRead(toast.id)),
                Some(ToastTarget::ToggleMinimise(toast.id)),
                Some(ToastTarget::Dismiss(toast.id)),
            ];
            for (label, target) in labels.into_iter().zip(targets) {
                let end = col + label.len() as u16;
                if let Some(target) = target {
                    self.controls.push(Control {
                        row: control_row,
                        columns: col..end,
                        target,
                    });
                    line.push(label.to_owned().cyan());
                } else {
                    line.push(label.to_owned().dark_grey());
                }
                line.push(style(" ".to_owned()));
                col = end + 1;
            }
            frame.rows[control_row as usize] = line;
            if !bottom {
                y += height;
            }
        }

        self.left = x;
        self.covered_rows = if bottom { y..rows - 1 } else { 0..y };

        // A release is valid only if the exact control survived every frame.
        // The row may still exist after its Read control disappeared.
        self.pressed = self.pressed.filter(|&target| self.has_target(target));
    }

    fn has_target(&self, target: ToastTarget) -> bool {
        self.controls.iter().any(|control| control.target == target)
    }

    pub fn key(&mut self, key: KeyEvent) -> bool {
        if self.terminal_blurred {
            return false;
        }
        let fresh = key.kind == KeyEventKind::Press;
        let Some(id) = self.selected else {
            if fresh && key.modifiers.is_empty() && key.code == KeyCode::Char('b') {
                self.selected = self.visible.first().copied();
            }
            return self.browsing();
        };
        if fresh
            && matches!(key.code, KeyCode::Tab | KeyCode::BackTab)
            && matches!(key.modifiers, KeyModifiers::NONE | KeyModifiers::SHIFT)
        {
            self.leave_browse();
            return false; // Continue the host's normal Tab traversal.
        }
        if !fresh || !key.modifiers.is_empty() {
            return true;
        }
        match key.code {
            KeyCode::Esc => self.leave_browse(),
            KeyCode::Up | KeyCode::Down => {
                let bottom = matches!(self.mount, Some((_, ToastPlacement::BottomRight)));
                if let Some(index) = self.visible.iter().position(|item| *item == id) {
                    let next = if (key.code == KeyCode::Down) != bottom {
                        index + 1
                    } else {
                        index.saturating_sub(1)
                    };
                    if let Some(&next) = self.visible.get(next) {
                        self.selected = Some(next);
                    }
                }
            }
            KeyCode::Char(c @ ('r' | 'm' | 'x')) => {
                let target = match c {
                    'r' => ToastTarget::MarkRead(id),
                    'm' => ToastTarget::ToggleMinimise(id),
                    _ => ToastTarget::Dismiss(id),
                };
                if self.has_target(target) {
                    self.stack.borrow_mut().apply(target);
                }
            }
            _ => {}
        }
        true
    }

    pub fn covers(&self, event: MouseEvent) -> bool {
        self.has_controls() && event.column >= self.left && self.covered_rows.contains(&event.row)
    }

    pub fn mouse(&mut self, event: MouseEvent) -> bool {
        if self.terminal_blurred {
            return true;
        }
        let covered = self.covers(event);
        let hit = self
            .controls
            .iter()
            .find(|control| control.row == event.row && control.columns.contains(&event.column))
            .map(|control| control.target);
        let pressed = self.pressed.take();
        if !event.modifiers.is_empty() {
            return covered;
        }
        match event.kind {
            MouseEventKind::Down(MouseButton::Left) => self.pressed = hit,
            MouseEventKind::Up(MouseButton::Left) if hit == pressed => {
                if let Some(target) = hit {
                    self.stack.borrow_mut().apply(target);
                }
            }
            _ => {}
        }
        covered
    }
}

// Preserve host styles up to the overlay boundary. A clipped wide glyph
// leaves a blank cell. Use the presenter's own sanitizer and grapheme rules.
fn prefix(spans: &[StyledContent<String>], width: u16) -> Vec<StyledContent<String>> {
    let mut visible = visible_spans(spans, width);
    let used: usize = visible
        .iter()
        .map(|span| column_width(span.content()))
        .sum();
    if used < usize::from(width) {
        visible.push(style(" ".repeat(usize::from(width) - used)));
    }
    visible
}
