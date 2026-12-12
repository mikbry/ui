//! Headless radio group — a small, fixed set of mutually-exclusive
//! options, exactly one selectable at a time (or none, until the user
//! picks one). #581's second "a small enum choice" component, structurally
//! close to [`SegmentedSelect`](super::segmented_select::SegmentedSelect)
//! but differing in the two ways native `<input type="radio">` groups and
//! shadcn's own `RadioGroup` do:
//!
//! - **Arrow-key navigation wraps** — `ArrowRight`/`ArrowDown` past the
//!   last option lands back on the first (and symmetrically backward),
//!   rather than `SegmentedSelect`'s deliberate clamp-at-the-ends. This
//!   matches the W3C APG "Radio Group" pattern (distinct from the
//!   "Tabs"/segmented-control pattern `SegmentedSelect` follows).
//! - **The initial selection is optional** (`Option<usize>`, not a
//!   `usize` defaulting to `0`) — a radio group can start with nothing
//!   checked, unlike a segmented control, which always has some option
//!   highlighted as "current."
//!
//! Mirrors every other headless component here: logic-only, identical
//! across every backend. A backend's render layer reads
//! [`RadioGroup::selected`] each frame and draws accordingly.

use super::traits::{Focusable, HeadlessComponent, KeyboardInteractable};
use crate::event::Event;
use crate::state::State;

/// State for a radio-group component.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RadioGroupState {
    pub selected: Option<usize>,
    pub option_count: usize,
    pub disabled: bool,
    pub focused: bool,
}

impl State for RadioGroupState {}

/// Events for a radio-group component.
#[derive(Debug, Clone)]
pub enum RadioGroupEvent {
    Select(usize),
    SelectNext,
    SelectPrevious,
    SelectFirst,
    SelectLast,
    Focus,
    Blur,
    KeyDown(String),
}

impl Event for RadioGroupEvent {}

/// Headless radio-group component with complete state management and a11y.
pub struct RadioGroup {
    state: RadioGroupState,
    on_change: Option<Box<dyn Fn(usize)>>,
}

impl RadioGroup {
    pub fn builder() -> RadioGroupBuilder {
        RadioGroupBuilder::new()
    }

    pub fn selected(&self) -> Option<usize> {
        self.state.selected
    }

    pub fn option_count(&self) -> usize {
        self.state.option_count
    }

    pub fn is_disabled(&self) -> bool {
        self.state.disabled
    }

    pub fn set_disabled(&mut self, disabled: bool) {
        self.state.disabled = disabled;
    }

    pub fn select(&mut self, index: usize) {
        if self.state.disabled || index >= self.state.option_count {
            return;
        }
        if self.state.selected != Some(index) {
            self.state.selected = Some(index);
            if let Some(on_change) = &self.on_change {
                on_change(index);
            }
        }
    }

    /// Moves to the next option, **wrapping** past the last option back to
    /// the first — see this module's own doc for why, unlike
    /// `SegmentedSelect::select_next`'s clamp. Selects the first option if
    /// nothing is selected yet, matching the W3C APG radio-group pattern's
    /// "an arrow key always lands on a real option."
    pub fn select_next(&mut self) {
        if self.state.option_count == 0 {
            return;
        }
        let next = match self.state.selected {
            Some(current) => (current + 1) % self.state.option_count,
            None => 0,
        };
        self.select(next);
    }

    /// Moves to the previous option, wrapping past the first option back
    /// to the last (see [`Self::select_next`]).
    pub fn select_previous(&mut self) {
        if self.state.option_count == 0 {
            return;
        }
        let previous = match self.state.selected {
            Some(current) => (current + self.state.option_count - 1) % self.state.option_count,
            None => self.state.option_count - 1,
        };
        self.select(previous);
    }

    pub fn select_first(&mut self) {
        self.select(0);
    }

    pub fn select_last(&mut self) {
        if self.state.option_count > 0 {
            self.select(self.state.option_count - 1);
        }
    }
}

impl HeadlessComponent for RadioGroup {
    type State = RadioGroupState;
    type Event = RadioGroupEvent;

    fn new() -> Self {
        Self {
            state: RadioGroupState {
                selected: None,
                option_count: 0,
                disabled: false,
                focused: false,
            },
            on_change: None,
        }
    }

    fn state(&self) -> &Self::State {
        &self.state
    }

    fn handle_event(&mut self, event: Self::Event) {
        match event {
            RadioGroupEvent::Select(index) => self.select(index),
            RadioGroupEvent::SelectNext => self.select_next(),
            RadioGroupEvent::SelectPrevious => self.select_previous(),
            RadioGroupEvent::SelectFirst => self.select_first(),
            RadioGroupEvent::SelectLast => self.select_last(),
            RadioGroupEvent::Focus => self.focus(),
            RadioGroupEvent::Blur => self.blur(),
            RadioGroupEvent::KeyDown(key) => self.handle_key_down(&key),
        }
    }
}

impl Focusable for RadioGroup {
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

/// `ArrowRight`/`ArrowDown` select (and wrap to) the next option,
/// `ArrowLeft`/`ArrowUp` the previous — the W3C APG "Radio Group" pattern.
/// Also the gamepad hook: a future dpad-to-action mapping (#203) calls the
/// same `select_next`/`select_previous` methods this match arm does.
impl KeyboardInteractable for RadioGroup {
    fn handle_key_down(&mut self, key: &str) {
        if self.state.disabled {
            return;
        }

        match key {
            "ArrowRight" | "ArrowDown" => self.select_next(),
            "ArrowLeft" | "ArrowUp" => self.select_previous(),
            "Home" => self.select_first(),
            "End" => self.select_last(),
            _ => {}
        }
    }

    fn handle_key_up(&mut self, _key: &str) {
        // No-op for radio group.
    }
}

/// Builder for the `RadioGroup` component.
pub struct RadioGroupBuilder {
    option_count: usize,
    selected: Option<usize>,
    disabled: bool,
    on_change: Option<Box<dyn Fn(usize)>>,
}

impl RadioGroupBuilder {
    pub fn new() -> Self {
        Self {
            option_count: 0,
            selected: None,
            disabled: false,
            on_change: None,
        }
    }

    pub fn option_count(mut self, option_count: usize) -> Self {
        self.option_count = option_count;
        self
    }

    pub fn selected(mut self, selected: usize) -> Self {
        self.selected = Some(selected);
        self
    }

    pub fn disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
        self
    }

    pub fn on_change<F: Fn(usize) + 'static>(mut self, f: F) -> Self {
        self.on_change = Some(Box::new(f));
        self
    }

    /// Builds the component, dropping an out-of-range initial `selected`
    /// to `None` rather than clamping it into range — unlike
    /// `SegmentedSelectBuilder::build`, an out-of-range radio selection
    /// has no sensible "nearest" option to snap to (there is no
    /// always-something-highlighted invariant to preserve).
    pub fn build(self) -> RadioGroup {
        let selected = self.selected.filter(|&index| index < self.option_count);
        RadioGroup {
            state: RadioGroupState {
                selected,
                option_count: self.option_count,
                disabled: self.disabled,
                focused: false,
            },
            on_change: self.on_change,
        }
    }
}

impl Default for RadioGroupBuilder {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::input::Key;

    #[test]
    fn select_next_and_previous_wrap_at_the_ends() {
        let mut group = RadioGroup::builder().option_count(3).selected(0).build();
        group.select_previous();
        assert_eq!(
            group.selected(),
            Some(2),
            "previous from the first option must wrap to the last"
        );
        group.select_next();
        group.select_next();
        assert_eq!(
            group.selected(),
            Some(1),
            "next from the last option must wrap to the first, then advance"
        );
    }

    #[test]
    fn select_next_from_nothing_selected_lands_on_the_first_option() {
        let mut group = RadioGroup::builder().option_count(3).build();
        assert_eq!(group.selected(), None);
        group.select_next();
        assert_eq!(group.selected(), Some(0));
    }

    #[test]
    fn select_previous_from_nothing_selected_lands_on_the_last_option() {
        let mut group = RadioGroup::builder().option_count(3).build();
        assert_eq!(group.selected(), None);
        group.select_previous();
        assert_eq!(group.selected(), Some(2));
    }

    #[test]
    fn arrow_keys_move_selection_via_the_shared_key_contract() {
        let mut group = RadioGroup::builder().option_count(3).selected(0).build();
        group.handle_key_down(Key::Right.as_str().unwrap());
        assert_eq!(group.selected(), Some(1));
        group.handle_key_down(Key::Left.as_str().unwrap());
        assert_eq!(group.selected(), Some(0));
    }

    #[test]
    fn home_and_end_jump_to_the_first_and_last_option() {
        let mut group = RadioGroup::builder().option_count(4).selected(1).build();
        group.handle_key_down("End");
        assert_eq!(group.selected(), Some(3));
        group.handle_key_down("Home");
        assert_eq!(group.selected(), Some(0));
    }

    #[test]
    fn disabled_group_ignores_every_mutation() {
        let mut group = RadioGroup::builder()
            .option_count(3)
            .selected(1)
            .disabled(true)
            .build();
        group.select(2);
        group.handle_key_down("ArrowRight");
        assert_eq!(group.selected(), Some(1));
    }

    #[test]
    fn zero_options_never_panics() {
        let mut group = RadioGroup::builder().build();
        group.select_next();
        group.select_previous();
        group.select(5);
        assert_eq!(group.selected(), None);
    }

    #[test]
    fn out_of_range_initial_selection_is_dropped_to_none() {
        let group = RadioGroup::builder().option_count(3).selected(99).build();
        assert_eq!(group.selected(), None);
    }

    #[test]
    fn selecting_an_out_of_range_index_is_a_no_op() {
        let mut group = RadioGroup::builder().option_count(3).selected(0).build();
        group.select(99);
        assert_eq!(group.selected(), Some(0));
    }

    #[test]
    fn on_change_fires_only_when_the_selection_actually_changes() {
        use std::cell::Cell;
        use std::rc::Rc;
        let calls = Rc::new(Cell::new(0));
        let calls_in = Rc::clone(&calls);
        let mut group = RadioGroup::builder()
            .option_count(3)
            .selected(0)
            .on_change(move |_| calls_in.set(calls_in.get() + 1))
            .build();
        group.select(0);
        assert_eq!(calls.get(), 0);
        group.select(1);
        assert_eq!(calls.get(), 1);
    }

    #[test]
    fn focus_and_blur_track_focused_state() {
        let mut group = RadioGroup::builder().option_count(3).build();
        assert!(!group.is_focused());
        group.focus();
        assert!(group.is_focused());
        group.blur();
        assert!(!group.is_focused());
    }
}
