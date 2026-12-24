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
use crate::state::ComponentState;
use mikui_runtime::{AccessAction, AccessRole, AccessSemantics, Direction};
use std::collections::HashMap;

/// State for a radio-group component.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RadioGroupState {
    pub selected: Option<usize>,
    pub option_count: usize,
    pub disabled: bool,
    pub focused: bool,
}

impl ComponentState for RadioGroupState {}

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
    live_order: Option<LiveOrder>,
    disabled_options: Vec<usize>,
    invalid_options: Vec<usize>,
    invalid: bool,
    required: bool,
    on_change: Option<Box<dyn Fn(usize)>>,
}

struct LiveOrder {
    indices: Vec<usize>,
    positions: HashMap<usize, usize>,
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

    /// An unavailable choice can retain its checked value. It is skipped by
    /// user input and by the group's sequential focus stop.
    pub fn option_disabled(&self, index: usize) -> bool {
        self.is_disabled() || index >= self.option_count() || self.disabled_options.contains(&index)
    }

    /// Reconcile visible options in their current order. An index still
    /// identifies the same choice even when it leaves this sequence.
    pub(crate) fn set_live_order(&mut self, order: Vec<usize>) -> bool {
        if self
            .live_order
            .as_ref()
            .is_some_and(|live| live.indices == order)
        {
            return false;
        }
        let positions = order
            .iter()
            .enumerate()
            .map(|(position, &index)| (index, position))
            .collect();
        self.live_order = Some(LiveOrder {
            indices: order,
            positions,
        });
        true
    }

    pub(crate) fn option_available(&self, index: usize) -> bool {
        !self.option_disabled(index) && self.position(index).is_some()
    }

    pub fn set_option_disabled(&mut self, index: usize, disabled: bool) -> bool {
        if index >= self.option_count() {
            return false;
        }
        let current = self.disabled_options.iter().position(|&id| id == index);
        match (current, disabled) {
            (Some(current), false) => {
                self.disabled_options.swap_remove(current);
                true
            }
            (None, true) => {
                self.disabled_options.push(index);
                true
            }
            _ => false,
        }
    }

    pub fn is_invalid(&self) -> bool {
        self.invalid
    }

    pub fn set_invalid(&mut self, invalid: bool) {
        self.invalid = invalid;
    }

    pub fn is_required(&self) -> bool {
        self.required
    }

    pub fn option_invalid(&self, index: usize) -> bool {
        index < self.option_count() && (self.is_invalid() || self.invalid_options.contains(&index))
    }

    /// The selected enabled choice owns Tab. Otherwise the first enabled
    /// choice receives focus without changing the selection.
    pub fn tab_stop(&self) -> Option<usize> {
        self.selected()
            .filter(|&index| self.option_available(index))
            .or_else(|| self.edge(true))
    }

    pub fn group_semantics(
        &self,
        name: Option<&str>,
        description: Option<&str>,
    ) -> AccessSemantics {
        AccessSemantics {
            role: AccessRole::RadioGroup,
            name: name.map(str::to_owned),
            description: description.map(str::to_owned),
            disabled: self.is_disabled(),
            ..Default::default()
        }
    }

    pub fn option_semantics(
        &self,
        index: usize,
        label: &str,
        description: Option<&str>,
    ) -> AccessSemantics {
        let disabled = self.option_disabled(index);
        let focusable = self.option_available(index);
        AccessSemantics {
            role: AccessRole::Radio(self.selected() == Some(index)),
            name: Some(label.into()),
            description: description.map(str::to_owned),
            disabled,
            focusable,
            actions: if focusable {
                vec![AccessAction::Press]
            } else {
                vec![]
            },
        }
    }

    pub fn select(&mut self, index: usize) {
        self.try_select(index);
    }

    /// Apply a selection and report whether it changed.
    pub fn try_select(&mut self, index: usize) -> bool {
        if !self.option_available(index) || self.selected() == Some(index) {
            return false;
        }
        self.state.selected = Some(index);
        if let Some(on_change) = &self.on_change {
            on_change(index);
        }
        true
    }

    /// Moves to the next option, **wrapping** past the last option back to
    /// the first — see this module's own doc for why, unlike
    /// `SegmentedSelect::select_next`'s clamp. Selects the first option if
    /// nothing is selected yet, matching the W3C APG radio-group pattern's
    /// "an arrow key always lands on a real option."
    pub fn select_next(&mut self) {
        if let Some(next) = self.adjacent(self.selected(), true) {
            self.select(next);
        }
    }

    /// Moves to the previous option, wrapping past the first option back
    /// to the last (see [`Self::select_next`]).
    pub fn select_previous(&mut self) {
        if let Some(previous) = self.adjacent(self.selected(), false) {
            self.select(previous);
        }
    }

    pub fn select_first(&mut self) {
        if let Some(first) = self.edge(true) {
            self.select(first);
        }
    }

    pub fn select_last(&mut self) {
        if let Some(last) = self.edge(false) {
            self.select(last);
        }
    }

    /// Apply a keyboard event relative to the focused choice, which can differ
    /// from the selected choice when the group has no selection or a disabled
    /// selection. The result is the choice that should take focus.
    pub fn key_from(&mut self, focused: usize, key: &str, direction: Direction) -> Option<usize> {
        if !self.option_available(focused) {
            return None;
        }
        let next = match key {
            " " | "Space" | "Spacebar" => focused,
            // Field navigation leaves document boundary keys to the host.
            // Legacy group-level handle_key_down still honors both keys.
            "Home" | "End" => return None,
            _ => self.navigation_target(Some(focused), key, direction)?,
        };
        self.select(next);
        Some(next)
    }

    fn navigation_target(
        &self,
        from: Option<usize>,
        key: &str,
        direction: Direction,
    ) -> Option<usize> {
        match key {
            "ArrowRight" => self.adjacent(from, direction == Direction::Ltr),
            "ArrowLeft" => self.adjacent(from, direction == Direction::Rtl),
            "ArrowDown" => self.adjacent(from, true),
            "ArrowUp" => self.adjacent(from, false),
            "Home" => self.edge(true),
            "End" => self.edge(false),
            _ => None,
        }
    }

    fn edge(&self, first: bool) -> Option<usize> {
        if self.is_disabled() {
            return None;
        }
        let mut enabled = (0..self.order_len()).filter_map(|position| self.enabled_at(position));
        if first {
            enabled.next()
        } else {
            enabled.next_back()
        }
    }

    fn adjacent(&self, from: Option<usize>, forward: bool) -> Option<usize> {
        if self.is_disabled() {
            return None;
        }
        let Some(from) = from.and_then(|index| self.position(index)) else {
            return self.edge(forward);
        };
        let count = self.order_len();
        let available = |position| self.enabled_at(position);
        if forward {
            (from + 1..count).chain(0..=from).find_map(available)
        } else {
            (0..from)
                .rev()
                .chain((from..count).rev())
                .find_map(available)
        }
    }

    fn order_len(&self) -> usize {
        self.live_order
            .as_ref()
            .map_or(self.option_count(), |order| order.indices.len())
    }

    fn position(&self, index: usize) -> Option<usize> {
        match &self.live_order {
            Some(order) => order.positions.get(&index).copied(),
            None => (index < self.option_count()).then_some(index),
        }
    }

    fn enabled_at(&self, position: usize) -> Option<usize> {
        let index = self
            .live_order
            .as_ref()
            .map_or(position, |order| order.indices[position]);
        (!self.option_disabled(index)).then_some(index)
    }
}

impl HeadlessComponent for RadioGroup {
    type State = RadioGroupState;
    type Event = RadioGroupEvent;

    fn new() -> Self {
        Self::builder().build()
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
        if let Some(next) = self.navigation_target(self.selected(), key, Direction::Ltr) {
            self.select(next);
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
    disabled_options: Vec<usize>,
    invalid_options: Vec<usize>,
    invalid: bool,
    required: bool,
    on_change: Option<Box<dyn Fn(usize)>>,
}

impl RadioGroupBuilder {
    pub fn new() -> Self {
        Self {
            option_count: 0,
            selected: None,
            disabled: false,
            disabled_options: vec![],
            invalid_options: vec![],
            invalid: false,
            required: false,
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

    pub fn disabled_options(mut self, indices: impl IntoIterator<Item = usize>) -> Self {
        self.disabled_options = indices.into_iter().collect();
        self.disabled_options.sort_unstable();
        self.disabled_options.dedup();
        self
    }

    pub fn invalid(mut self, invalid: bool) -> Self {
        self.invalid = invalid;
        self
    }

    pub fn invalid_options(mut self, indices: impl IntoIterator<Item = usize>) -> Self {
        self.invalid_options = indices.into_iter().collect();
        self
    }

    pub fn required(mut self, required: bool) -> Self {
        self.required = required;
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
            live_order: None,
            disabled_options: self.disabled_options,
            invalid_options: self.invalid_options,
            invalid: self.invalid,
            required: self.required,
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
    fn tab_stop_skips_disabled_radios_without_changing_the_checked_value() {
        let mut group = RadioGroup::builder()
            .option_count(4)
            .selected(0)
            .disabled_options([0, 1, 1])
            .build();
        assert_eq!(group.selected(), Some(0));
        assert_eq!(group.tab_stop(), Some(2));
        assert!(!group.try_select(1));
        assert!(!group.try_select(4));
        assert_eq!(
            group.option_semantics(0, "Previous", None).role,
            AccessRole::Radio(true)
        );
        assert!(group.option_semantics(0, "Previous", None).disabled);
        assert!(group.set_option_disabled(2, true));
        assert!(!group.set_option_disabled(2, true));
        assert_eq!(group.tab_stop(), Some(3));
        assert!(group.set_option_disabled(0, false));
        assert_eq!(group.tab_stop(), Some(0));
        group.set_disabled(true);
        assert_eq!(group.tab_stop(), None);
        assert_eq!(group.selected(), Some(0));
    }

    #[test]
    fn composed_navigation_wraps_from_focus_skips_disabled_and_reads_live_direction() {
        let mut group = RadioGroup::builder()
            .option_count(5)
            .disabled_options([0, 2, 4])
            .build();
        assert_eq!(group.tab_stop(), Some(1));
        assert_eq!(group.selected(), None);
        assert_eq!(group.key_from(1, "ArrowDown", Direction::Rtl), Some(3));
        assert_eq!(group.key_from(3, "ArrowDown", Direction::Rtl), Some(1));
        assert_eq!(group.key_from(1, "ArrowLeft", Direction::Rtl), Some(3));
        assert_eq!(group.key_from(1, "ArrowRight", Direction::Ltr), Some(3));
        assert_eq!(group.key_from(3, "ArrowRight", Direction::Rtl), Some(1));
        assert_eq!(group.key_from(1, "End", Direction::Rtl), None);
        assert_eq!(group.key_from(3, "Home", Direction::Rtl), None);
        assert_eq!(group.key_from(2, "ArrowRight", Direction::Ltr), None);
        assert_eq!(group.key_from(3, "Enter", Direction::Ltr), None);
        assert_eq!(group.key_from(3, " ", Direction::Ltr), Some(3));
        assert_eq!(group.selected(), Some(3));
    }

    #[test]
    fn a_fully_disabled_group_never_selects_or_calls_back() {
        let mut group = RadioGroup::builder()
            .option_count(2)
            .disabled_options([0, 1])
            .on_change(|_| panic!("a disabled option cannot change the value"))
            .build();
        group.select_next();
        group.select_previous();
        group.select_first();
        group.select_last();
        assert_eq!(group.key_from(0, " ", Direction::Ltr), None);
        assert_eq!(group.selected(), None);
        assert_eq!(group.tab_stop(), None);
    }

    #[test]
    fn modern_keyboard_and_pointer_selection_notify_only_on_change() {
        use std::{cell::RefCell, rc::Rc};

        let calls = Rc::new(RefCell::new(Vec::new()));
        let mut group = RadioGroup::builder()
            .option_count(3)
            .disabled_options([1])
            .on_change({
                let calls = Rc::clone(&calls);
                move |index| calls.borrow_mut().push(index)
            })
            .build();
        assert!(group.try_select(0));
        assert_eq!(group.key_from(0, " ", Direction::Ltr), Some(0));
        assert!(!group.try_select(1));
        assert_eq!(group.key_from(0, "ArrowDown", Direction::Ltr), Some(2));
        assert!(!group.try_select(2));
        assert_eq!(calls.borrow().as_slice(), [0, 2]);
    }

    #[test]
    fn semantics_expose_separate_group_and_option_validation() {
        let mut group = RadioGroup::builder()
            .option_count(2)
            .selected(1)
            .invalid_options([0])
            .required(true)
            .build();
        assert!(!group.is_invalid());
        assert!(group.is_required());
        assert!(group.option_invalid(0));
        assert!(!group.option_invalid(1));
        group.set_invalid(true);
        assert!(group.option_invalid(1));
        assert!(!group.option_invalid(2));
        let root = group.group_semantics(Some("Delivery"), None);
        assert_eq!(root.role, AccessRole::RadioGroup);
        assert_eq!(root.name.as_deref(), Some("Delivery"));
        assert!(!root.focusable);
        let choice = group.option_semantics(1, "Express", Some("Arrives tomorrow"));
        assert_eq!(choice.role, AccessRole::Radio(true));
        assert_eq!(choice.name.as_deref(), Some("Express"));
        assert_eq!(choice.description.as_deref(), Some("Arrives tomorrow"));
        assert!(choice.focusable);
        assert_eq!(choice.actions, [AccessAction::Press]);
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
