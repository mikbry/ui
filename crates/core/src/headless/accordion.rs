//! Headless accordion — a managed set of disclosure items (#582), single-
//! or multiple-open. Pure logic: an `Accordion` is a `Vec<bool>` of
//! open/closed flags plus a `focused_index` for arrow-key navigation
//! between triggers, no rendering concerns at all — same shape
//! [`super::segmented_select::SegmentedSelect`] uses for its own
//! "exactly one active" invariant, generalized here to "exactly one, or
//! any number, open" depending on [`Accordion::multiple`].

use super::traits::{Focusable, HeadlessComponent, KeyboardInteractable};
use crate::event::Event;
use crate::state::State;

#[derive(Debug, Clone, Default)]
pub struct AccordionState {
    pub open: Vec<bool>,
    pub multiple: bool,
    pub focused_index: Option<usize>,
    pub focused: bool,
}

impl State for AccordionState {}

#[derive(Debug, Clone)]
pub enum AccordionEvent {
    Toggle(usize),
    FocusNext,
    FocusPrevious,
    Focus,
    Blur,
    KeyDown(String),
}

impl Event for AccordionEvent {}

pub struct Accordion {
    state: AccordionState,
}

impl Accordion {
    pub fn builder() -> AccordionBuilder {
        AccordionBuilder::new()
    }

    pub fn item_count(&self) -> usize {
        self.state.open.len()
    }

    pub fn is_open(&self, index: usize) -> bool {
        self.state.open.get(index).copied().unwrap_or(false)
    }

    pub fn focused_index(&self) -> Option<usize> {
        self.state.focused_index
    }

    /// Toggle `index`'s open state. In single mode (`multiple == false`),
    /// opening an item closes every other one — shadcn's own
    /// `accordion.tsx` `type="single"` shape (a `Radix` radio-like
    /// invariant, not an independent checkbox per item).
    pub fn toggle(&mut self, index: usize) {
        if index >= self.state.open.len() {
            return;
        }
        let opening = !self.state.open[index];
        if !self.state.multiple {
            for open in &mut self.state.open {
                *open = false;
            }
        }
        self.state.open[index] = opening;
    }

    pub fn focus_next(&mut self) {
        if self.state.open.is_empty() {
            return;
        }
        let next = match self.state.focused_index {
            Some(index) if index + 1 < self.state.open.len() => index + 1,
            _ => 0,
        };
        self.state.focused_index = Some(next);
    }

    pub fn focus_previous(&mut self) {
        if self.state.open.is_empty() {
            return;
        }
        let previous = match self.state.focused_index {
            Some(0) | None => self.state.open.len() - 1,
            Some(index) => index - 1,
        };
        self.state.focused_index = Some(previous);
    }
}

impl HeadlessComponent for Accordion {
    type State = AccordionState;
    type Event = AccordionEvent;

    fn new() -> Self {
        Self {
            state: AccordionState::default(),
        }
    }

    fn state(&self) -> &Self::State {
        &self.state
    }

    fn handle_event(&mut self, event: Self::Event) {
        match event {
            AccordionEvent::Toggle(index) => self.toggle(index),
            AccordionEvent::FocusNext => self.focus_next(),
            AccordionEvent::FocusPrevious => self.focus_previous(),
            AccordionEvent::Focus => self.focus(),
            AccordionEvent::Blur => self.blur(),
            AccordionEvent::KeyDown(key) => self.handle_key_down(&key),
        }
    }
}

impl Focusable for Accordion {
    fn focus(&mut self) {
        self.state.focused = true;
    }

    fn blur(&mut self) {
        self.state.focused = false;
    }

    fn is_focused(&self) -> bool {
        self.state.focused
    }
}

impl KeyboardInteractable for Accordion {
    fn handle_key_down(&mut self, key: &str) {
        match key {
            "ArrowDown" => self.focus_next(),
            "ArrowUp" => self.focus_previous(),
            "Enter" | " " => {
                if let Some(index) = self.state.focused_index {
                    self.toggle(index);
                }
            }
            _ => {}
        }
    }

    fn handle_key_up(&mut self, _key: &str) {}
}

pub struct AccordionBuilder {
    open: Vec<bool>,
    multiple: bool,
}

impl AccordionBuilder {
    pub fn new() -> Self {
        Self {
            open: Vec::new(),
            multiple: false,
        }
    }

    pub fn item(mut self, open: bool) -> Self {
        self.open.push(open);
        self
    }

    pub fn items_from(mut self, open: impl IntoIterator<Item = bool>) -> Self {
        self.open.extend(open);
        self
    }

    pub fn multiple(mut self, multiple: bool) -> Self {
        self.multiple = multiple;
        self
    }

    /// Builds the accordion, enforcing the single-mode invariant on the
    /// *initial* `open` values too — if the caller passed more than one
    /// `item(true)` with `multiple(false)`, only the first stays open, the
    /// same "last write wins for the invariant" rule [`Accordion::toggle`]
    /// enforces at runtime.
    pub fn build(self) -> Accordion {
        let mut open = self.open;
        if !self.multiple {
            let mut seen_open = false;
            for flag in &mut open {
                if *flag {
                    if seen_open {
                        *flag = false;
                    }
                    seen_open = true;
                }
            }
        }
        Accordion {
            state: AccordionState {
                open,
                multiple: self.multiple,
                focused_index: None,
                focused: false,
            },
        }
    }
}

impl Default for AccordionBuilder {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn single_mode_opening_one_item_closes_the_others() {
        let mut accordion = Accordion::builder()
            .item(true)
            .item(false)
            .item(false)
            .build();
        assert!(accordion.is_open(0));

        accordion.toggle(1);
        assert!(!accordion.is_open(0), "opening item 1 must close item 0");
        assert!(accordion.is_open(1));
        assert!(!accordion.is_open(2));
    }

    #[test]
    fn single_mode_toggling_the_open_item_closes_it_with_nothing_left_open() {
        let mut accordion = Accordion::builder().item(true).item(false).build();
        accordion.toggle(0);
        assert!(!accordion.is_open(0));
        assert!(!accordion.is_open(1));
    }

    #[test]
    fn multiple_mode_items_toggle_independently() {
        let mut accordion = Accordion::builder()
            .multiple(true)
            .item(false)
            .item(false)
            .build();
        accordion.toggle(0);
        accordion.toggle(1);
        assert!(accordion.is_open(0));
        assert!(accordion.is_open(1), "multiple mode must not close item 0");
    }

    #[test]
    fn build_enforces_the_single_mode_invariant_on_initial_values() {
        let accordion = Accordion::builder().item(true).item(true).build();
        assert!(accordion.is_open(0));
        assert!(
            !accordion.is_open(1),
            "only the first item(true) may stay open in single mode"
        );
    }

    #[test]
    fn focus_next_and_previous_wrap() {
        let mut accordion = Accordion::builder()
            .item(false)
            .item(false)
            .item(false)
            .build();
        assert_eq!(accordion.focused_index(), None);
        accordion.focus_next();
        assert_eq!(accordion.focused_index(), Some(0));
        accordion.focus_previous();
        assert_eq!(
            accordion.focused_index(),
            Some(2),
            "must wrap to the last item"
        );
        accordion.focus_next();
        assert_eq!(
            accordion.focused_index(),
            Some(0),
            "must wrap to the first item"
        );
    }

    #[test]
    fn toggle_out_of_range_is_a_no_op() {
        let mut accordion = Accordion::builder().item(false).build();
        accordion.toggle(5);
        assert!(!accordion.is_open(0));
    }

    #[test]
    fn enter_and_space_toggle_the_focused_item() {
        let mut accordion = Accordion::builder().item(false).item(false).build();
        accordion.focus_next();
        accordion.handle_key_down("Enter");
        assert!(accordion.is_open(0));
        accordion.handle_key_down(" ");
        assert!(!accordion.is_open(0));
    }

    #[test]
    fn focus_lifecycle_matches_other_headless_components() {
        let mut accordion = Accordion::builder().item(false).build();
        assert!(!accordion.is_focused());
        accordion.focus();
        assert!(accordion.is_focused());
        accordion.blur();
        assert!(!accordion.is_focused());
    }
}
