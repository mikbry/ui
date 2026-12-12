//! Keyboard/cursor Sheet adapter. No terminal mouse capture or outside-press
//! API: terminal pointer dismissal is outside this adapter's scope. The host
//! routes keys here before background controls, dispatches returned activations,
//! validates focus-return IDs and redraws its background after closing.
use std::io::{self, Write};

use crossterm::{cursor::MoveTo, event::KeyCode, queue, style::Print};
use mikui_core::{
    geometry::{Point, Rect, Size},
    headless::Sheet,
    overlay::OverlayStack,
};
use mikui_runtime::NodeId;
use unicode_segmentation::UnicodeSegmentation;
use unicode_width::UnicodeWidthStr;

fn node() -> NodeId {
    NodeId::from_raw(0, 0)
}

#[derive(Debug, Default, PartialEq, Eq)]
pub struct SheetKeyOutcome {
    pub consumed: bool,
    pub activate: Option<NodeId>,
    pub refocus: Option<NodeId>,
}

pub struct ConsoleSheet {
    model: Sheet,
    stack: OverlayStack,
    focus: Option<NodeId>,
}

impl ConsoleSheet {
    pub fn new(mut model: Sheet) -> Self {
        model.close();
        Self {
            model,
            stack: OverlayStack::new(),
            focus: None,
        }
    }
    pub fn is_open(&self) -> bool {
        self.model.is_open()
    }
    pub fn focus(&self) -> Option<NodeId> {
        self.focus
    }
    pub fn set_trigger_disabled(&mut self, disabled: bool) {
        self.model.set_trigger_disabled(disabled);
    }

    /// Dimensions/extent are terminal cells. `owned` is the host's ordered
    /// list of enabled, mounted controls. An empty panel still owns keyboard
    /// input and Escape. Opening again refreshes geometry/controls in place.
    /// Zero columns or rows close and clear the entry, returning false without
    /// a focus-return request. After a valid resize, the host must call `open`
    /// again with current controls/trigger; focus starts at the first control.
    pub fn open(
        &mut self,
        columns: u16,
        rows: u16,
        trigger: Option<NodeId>,
        owned: Vec<NodeId>,
    ) -> bool {
        let viewport = Rect::new(Point::ZERO, Size::new(columns as f32, rows as f32));
        let Some(entry) = self.model.entry(node(), trigger, viewport, owned) else {
            self.close();
            return false;
        };
        if !self.focus.is_some_and(|node| entry.owned.contains(&node)) {
            self.focus = entry.owned.first().copied();
        }
        self.stack.push(entry);
        self.model.open();
        true
    }

    pub fn activate_trigger(
        &mut self,
        columns: u16,
        rows: u16,
        trigger: NodeId,
        owned: Vec<NodeId>,
    ) -> bool {
        !self.model.trigger_disabled() && self.open(columns, rows, Some(trigger), owned)
    }

    /// Also used for unmount. No pending activation survives closing.
    pub fn close(&mut self) -> Option<NodeId> {
        self.model.close();
        self.focus = None;
        self.stack.remove(node()).and_then(|entry| entry.trigger)
    }

    /// Pass only fresh key presses (not release/repeat) from crossterm.
    /// Tab/BackTab wrap within the panel; Enter/Space identify an owned control
    /// for the host to activate. Other keys stay panel-owned for host editing.
    pub fn key(&mut self, key: KeyCode) -> SheetKeyOutcome {
        if !self.is_open() {
            return SheetKeyOutcome::default();
        }
        let mut outcome = SheetKeyOutcome {
            consumed: true,
            ..Default::default()
        };
        match key {
            KeyCode::Esc if self.stack.escape_target() == Some(node()) => {
                outcome.refocus = self.close()
            }
            KeyCode::Tab | KeyCode::BackTab => {
                let owned = self.stack.top_owned();
                if !owned.is_empty() {
                    let current = self
                        .focus
                        .and_then(|n| owned.iter().position(|&id| id == n))
                        .unwrap_or(0);
                    let next = if key == KeyCode::BackTab {
                        (current + owned.len() - 1) % owned.len()
                    } else {
                        (current + 1) % owned.len()
                    };
                    self.focus = Some(owned[next]);
                }
            }
            KeyCode::Enter | KeyCode::Char(' ') => outcome.activate = self.focus,
            _ => {}
        }
        outcome
    }

    /// Paint only the panel, clipped to terminal cells. The host supplies
    /// content/focus labels and owns any interactive editor. Call `open` with
    /// fresh dimensions before painting after resize. No raw mode is changed.
    pub fn paint(&self, output: &mut impl Write, lines: &[&str]) -> io::Result<()> {
        let Some(panel) = self.stack.top_rect() else {
            return Ok(());
        };
        let width = panel.size.width.floor() as usize;
        for row in 0..panel.size.height.floor() as usize {
            let line = lines.get(row).copied().unwrap_or("");
            let mut cells = 0;
            let mut text = String::new();
            for cluster in line.graphemes(true) {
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

#[cfg(test)]
mod tests {
    use super::*;
    use mikui_core::overlay::Side;
    fn node(index: u32) -> NodeId {
        NodeId::from_raw(index, 0)
    }

    #[test]
    fn focus_dismiss_restore_disabled_absent_and_refresh() {
        let mut sheet = ConsoleSheet::new(Sheet::new().extent(30.0));
        sheet.set_trigger_disabled(true);
        assert!(!sheet.activate_trigger(80, 24, node(9), vec![node(1)]));
        for trigger in [Some(node(9)), None] {
            assert!(sheet.open(80, 24, trigger, vec![node(1), node(2)]));
            assert_eq!(sheet.focus(), Some(node(1)));
            sheet.key(KeyCode::BackTab);
            assert_eq!(sheet.focus(), Some(node(2)));
            sheet.open(60, 20, trigger, vec![node(1), node(2)]);
            assert_eq!(sheet.focus(), Some(node(2)));
            sheet.key(KeyCode::Tab);
            assert_eq!(sheet.key(KeyCode::Enter).activate, Some(node(1)));
            assert_eq!(sheet.key(KeyCode::Esc).refocus, trigger);
            assert!(!sheet.key(KeyCode::Enter).consumed);
            assert_eq!(sheet.focus(), None);
        }
        sheet.open(80, 24, None, vec![]);
        assert_eq!(sheet.key(KeyCode::Tab).activate, None);
        assert_eq!(sheet.key(KeyCode::Enter).activate, None);
        sheet.close();
        assert!(sheet.stack.is_empty());
    }

    #[test]
    fn paints_bounded_cells_for_every_edge_and_nothing_after_cleanup() {
        for side in [Side::Left, Side::Right, Side::Top, Side::Bottom] {
            let mut sheet = ConsoleSheet::new(Sheet::new().side(side).extent(4.0));
            sheet.open(8, 4, None, vec![]);
            let mut bytes = Vec::new();
            sheet
                .paint(&mut bytes, &["界界界", "safe\x1b[31m"])
                .unwrap();
            let text = String::from_utf8(bytes).unwrap();
            assert!(!text.contains("\x1b[31m"));
            assert!(text.contains("界界"));
            sheet.close();
            let mut bytes = Vec::new();
            sheet.paint(&mut bytes, &["closed"]).unwrap();
            assert!(bytes.is_empty());
        }
    }

    #[test]
    fn invalid_resize_clears_stale_input_and_paint_then_valid_open_recovers() {
        for side in [Side::Left, Side::Right, Side::Top, Side::Bottom] {
            for (columns, rows) in [(0, 4), (8, 0), (0, 0)] {
                let mut sheet = ConsoleSheet::new(Sheet::new().side(side).extent(4.0));
                assert!(sheet.open(8, 4, Some(node(9)), vec![node(1), node(2)]));
                sheet.key(KeyCode::Tab);
                assert_eq!(sheet.key(KeyCode::Enter).activate, Some(node(2)));
                let mut bytes = Vec::new();
                sheet.paint(&mut bytes, &["before resize"]).unwrap();
                assert!(!bytes.is_empty());

                assert!(!sheet.open(columns, rows, Some(node(9)), vec![node(1), node(2)]));
                assert!(!sheet.is_open());
                assert_eq!(sheet.focus(), None);
                for key in [
                    KeyCode::Enter,
                    KeyCode::Char(' '),
                    KeyCode::Tab,
                    KeyCode::BackTab,
                    KeyCode::Esc,
                ] {
                    assert_eq!(sheet.key(key), SheetKeyOutcome::default());
                }
                bytes.clear();
                sheet.paint(&mut bytes, &["stale paint"]).unwrap();
                assert!(bytes.is_empty());
                assert_eq!(sheet.close(), None);

                // Recovery uses fresh dimensions, controls and return identity.
                assert!(sheet.open(6, 3, Some(node(8)), vec![node(3), node(4)]));
                assert_eq!(sheet.focus(), Some(node(3)));
                assert_eq!(sheet.key(KeyCode::Enter).activate, Some(node(3)));
                sheet.key(KeyCode::BackTab);
                assert_eq!(sheet.key(KeyCode::Char(' ')).activate, Some(node(4)));
                sheet.paint(&mut bytes, &["fresh"]).unwrap();
                assert!(!bytes.is_empty());
                assert_eq!(sheet.key(KeyCode::Esc).refocus, Some(node(8)));
            }
        }
    }
}
