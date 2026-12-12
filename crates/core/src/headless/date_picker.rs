//! Bounded popup policy composed with a caller-owned Gregorian [`Calendar`].
//! Calendar remains the single source of dates, bounds, focus and selection.
//! Hosts own mounting, trusted input, subtree hit testing and focus restoration.
use super::{Calendar, CalendarDate, Focusable};
use crate::{
    geometry::Rect,
    overlay::{DismissOn, OverlayEntry, PopoverState},
};
use mikui_runtime::NodeId;

/// Optional single date, no parsing/clock/locale or text-entry policy. Selecting
/// an allowed date (including the current selection) or clearing dismisses.
/// Calendar callbacks report value changes only; dismissal never changes value.
#[derive(Default)]
pub struct DatePicker {
    popup: PopoverState,
}
impl DatePicker {
    pub fn new() -> Self {
        Self::default()
    }
    pub fn is_open(&self) -> bool {
        self.popup.is_open()
    }
    /// Opening resets day focus to the selected date, or the last active date
    /// for an empty value. Both are deterministic and already range-validated.
    pub fn open(&mut self, calendar: &mut Calendar) -> bool {
        if self.is_open() || calendar.is_disabled() {
            return false;
        }
        if let Some(selected) = calendar.selected() {
            calendar.focus_date(selected);
        }
        calendar.focus();
        self.popup.open();
        true
    }
    pub fn close(&mut self, calendar: &mut Calendar) -> bool {
        if !self.is_open() {
            return false;
        }
        self.popup.close();
        calendar.blur();
        true
    }
    /// Host updates may select while closed; rejected dates neither dismiss
    /// nor emit a value change. Selecting the same valid value still dismisses.
    pub fn select(&mut self, calendar: &mut Calendar, date: CalendarDate) -> bool {
        if !calendar.select(date) {
            return false;
        }
        self.close(calendar);
        true
    }
    pub fn clear(&mut self, calendar: &mut Calendar) -> bool {
        if calendar.is_disabled() {
            return false;
        }
        calendar.clear();
        self.close(calendar);
        true
    }
    /// Disabling dismisses; re-enabling does not reopen. Structural range
    /// changes use Calendar::set_range, including repair while disabled.
    pub fn set_disabled(&mut self, calendar: &mut Calendar, disabled: bool) {
        calendar.set_disabled(disabled);
        if disabled {
            self.close(calendar);
        }
    }
    /// Nonmodal subtree ownership and topmost Escape/outside/focus-loss policy
    /// reuse the existing overlay contract. Hosts supply live identities only.
    pub fn entry(
        &self,
        node: NodeId,
        trigger: Option<NodeId>,
        rect: Rect,
        owned: Vec<NodeId>,
    ) -> OverlayEntry {
        OverlayEntry {
            node,
            trigger,
            rect,
            owned,
            modal: false,
            dismiss: DismissOn::popover(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        geometry::{Point, Size},
        headless::{CalendarRange, HeadlessComponent},
        overlay::OverlayStack,
    };
    use std::{cell::RefCell, rc::Rc};
    fn d(day: u8) -> CalendarDate {
        CalendarDate::new(2024, 2, day).unwrap()
    }
    #[test]
    fn deterministic_selection_clear_dismiss_and_disabled_repair() {
        let changes = Rc::new(RefCell::new(Vec::new()));
        let out = changes.clone();
        let mut calendar = Calendar::new(d(1), CalendarRange::new(d(10), d(29)).unwrap())
            .on_change(move |date| out.borrow_mut().push(date));
        let mut picker = DatePicker::new();
        assert_eq!(calendar.state().active, d(10));
        assert!(picker.open(&mut calendar));
        assert!(!picker.open(&mut calendar));
        assert!(!picker.select(&mut calendar, d(9)));
        assert!(picker.is_open());
        assert!(picker.select(&mut calendar, d(29)));
        assert!(!picker.is_open());
        picker.open(&mut calendar);
        calendar.focus_date(d(15));
        picker.close(&mut calendar);
        assert_eq!(calendar.selected(), Some(d(29)));
        picker.open(&mut calendar);
        assert_eq!(calendar.state().active, d(29));
        picker.select(&mut calendar, d(29));
        picker.open(&mut calendar);
        assert!(picker.clear(&mut calendar));
        assert!(!picker.is_open());
        assert!(picker.clear(&mut calendar));
        picker.select(&mut calendar, d(20));
        picker.open(&mut calendar);
        picker.set_disabled(&mut calendar, true);
        assert!(!picker.is_open());
        assert!(!calendar.is_focused());
        assert!(!picker.open(&mut calendar));
        assert!(!picker.clear(&mut calendar));
        assert!(!picker.select(&mut calendar, d(21)));
        calendar.set_range(CalendarRange::new(d(22), d(23)).unwrap());
        assert_eq!(calendar.selected(), None);
        assert_eq!(calendar.state().active, d(22));
        picker.set_disabled(&mut calendar, false);
        assert!(!picker.is_open());
        assert_eq!(*changes.borrow(), [Some(d(29)), None, Some(d(20)), None]);
    }
    #[test]
    fn shared_stack_top_order_subtree_identity_and_removal() {
        let picker = DatePicker::new();
        let parent = NodeId::from_raw(1, 0);
        let child = NodeId::from_raw(2, 0);
        let trigger = NodeId::from_raw(3, 0);
        let day = NodeId::from_raw(4, 0);
        let rect = Rect::new(Point::new(10.0, 10.0), Size::new(100.0, 100.0));
        let mut stack = OverlayStack::new();
        stack.push(picker.entry(parent, Some(trigger), rect, vec![day]));
        assert!(!stack.outside_press_dismisses(Point::ZERO, Some(day)));
        assert!(!stack.focus_loss_dismisses(Some(day)));
        assert!(stack.outside_press_dismisses(Point::ZERO, None));
        stack.push(picker.entry(child, Some(day), rect, vec![]));
        assert_eq!(stack.escape_target(), Some(child));
        stack.remove(child);
        assert_eq!(stack.escape_target(), Some(parent));
        assert_eq!(stack.remove(parent).unwrap().trigger, Some(trigger));
        assert!(stack.is_empty());
    }
}
