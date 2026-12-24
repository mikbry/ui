//! Headless tabs — a small, fixed set of mutually-exclusive panels, exactly
//! one visible at a time. #581's last "small enum choice" component,
//! structurally close to
//! [`SegmentedSelect`](super::segmented_select::SegmentedSelect) (always
//! has something selected, unlike
//! [`RadioGroup`](super::radio_group::RadioGroup)'s `Option<usize>`)
//! but differing in one way, matching the
//! W3C APG "Tabs" pattern: **arrow-key navigation wraps**, the same as
//! `RadioGroup`'s own departure from `SegmentedSelect`'s deliberate
//! clamp-at-the-ends — the APG pattern explicitly describes focus wrapping
//! past the last/first tab, unlike a segmented control.
//!
//! Mirrors every other headless component here: logic-only, identical
//! across every backend. A backend's render layer reads [`Tabs::selected`]
//! each frame and draws/shows-hides the matching panel accordingly.

use super::traits::{Focusable, HeadlessComponent, KeyboardInteractable};
use crate::event::Event;
use crate::state::ComponentState;

/// State for a tabs component.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TabsState {
    pub selected: usize,
    pub tab_count: usize,
    pub disabled: bool,
    pub focused: bool,
}

impl ComponentState for TabsState {}

/// Events for a tabs component.
#[derive(Debug, Clone)]
pub enum TabsEvent {
    Select(usize),
    SelectNext,
    SelectPrevious,
    SelectFirst,
    SelectLast,
    Focus,
    Blur,
    KeyDown(String),
}

impl Event for TabsEvent {}

/// Headless tabs component with complete state management and a11y.
pub struct Tabs {
    state: TabsState,
    on_change: Option<Box<dyn Fn(usize)>>,
}

impl Tabs {
    pub fn builder() -> TabsBuilder {
        TabsBuilder::new()
    }

    pub fn selected(&self) -> usize {
        self.state.selected
    }

    pub fn tab_count(&self) -> usize {
        self.state.tab_count
    }

    pub fn is_disabled(&self) -> bool {
        self.state.disabled
    }

    pub fn set_disabled(&mut self, disabled: bool) {
        self.state.disabled = disabled;
    }

    pub fn select(&mut self, index: usize) {
        if self.state.disabled || self.state.tab_count == 0 {
            return;
        }
        let index = index.min(self.state.tab_count - 1);
        if self.state.selected != index {
            self.state.selected = index;
            if let Some(on_change) = &self.on_change {
                on_change(index);
            }
        }
    }

    /// Moves to the next tab, **wrapping** past the last tab back to the
    /// first — see this module's own doc for why, unlike
    /// `SegmentedSelect::select_next`'s clamp.
    pub fn select_next(&mut self) {
        if self.state.tab_count == 0 {
            return;
        }
        self.select((self.state.selected + 1) % self.state.tab_count);
    }

    /// Moves to the previous tab, wrapping past the first tab back to the
    /// last (see [`Self::select_next`]).
    pub fn select_previous(&mut self) {
        if self.state.tab_count == 0 {
            return;
        }
        self.select((self.state.selected + self.state.tab_count - 1) % self.state.tab_count);
    }

    pub fn select_first(&mut self) {
        self.select(0);
    }

    pub fn select_last(&mut self) {
        if self.state.tab_count > 0 {
            self.select(self.state.tab_count - 1);
        }
    }
}

impl HeadlessComponent for Tabs {
    type State = TabsState;
    type Event = TabsEvent;

    fn new() -> Self {
        Self {
            state: TabsState {
                selected: 0,
                tab_count: 0,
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
            TabsEvent::Select(index) => self.select(index),
            TabsEvent::SelectNext => self.select_next(),
            TabsEvent::SelectPrevious => self.select_previous(),
            TabsEvent::SelectFirst => self.select_first(),
            TabsEvent::SelectLast => self.select_last(),
            TabsEvent::Focus => self.focus(),
            TabsEvent::Blur => self.blur(),
            TabsEvent::KeyDown(key) => self.handle_key_down(&key),
        }
    }
}

impl Focusable for Tabs {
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

/// `ArrowRight`/`ArrowDown` select (and wrap to) the next tab,
/// `ArrowLeft`/`ArrowUp` the previous — the W3C APG "Tabs" pattern. Also
/// the gamepad hook: a future dpad-to-action mapping (#203) calls the same
/// `select_next`/`select_previous` methods this match arm does.
impl KeyboardInteractable for Tabs {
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
        // No-op for tabs.
    }
}

/// Builder for the `Tabs` component.
pub struct TabsBuilder {
    tab_count: usize,
    selected: usize,
    disabled: bool,
    on_change: Option<Box<dyn Fn(usize)>>,
}

impl TabsBuilder {
    pub fn new() -> Self {
        Self {
            tab_count: 0,
            selected: 0,
            disabled: false,
            on_change: None,
        }
    }

    pub fn tab_count(mut self, tab_count: usize) -> Self {
        self.tab_count = tab_count;
        self
    }

    pub fn selected(mut self, selected: usize) -> Self {
        self.selected = selected;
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

    /// Builds the component, clamping an out-of-range initial `selected`
    /// into `0..tab_count` rather than leaving it dangling — same contract
    /// as `SegmentedSelectBuilder::build`: a `Tabs` always has an active
    /// tab once it has at least one.
    pub fn build(self) -> Tabs {
        let selected = if self.tab_count == 0 {
            0
        } else {
            self.selected.min(self.tab_count - 1)
        };
        Tabs {
            state: TabsState {
                selected,
                tab_count: self.tab_count,
                disabled: self.disabled,
                focused: false,
            },
            on_change: self.on_change,
        }
    }
}

impl Default for TabsBuilder {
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
        let mut tabs = Tabs::builder().tab_count(3).selected(0).build();
        tabs.select_previous();
        assert_eq!(
            tabs.selected(),
            2,
            "previous from the first tab must wrap to the last"
        );
        tabs.select_next();
        tabs.select_next();
        assert_eq!(
            tabs.selected(),
            1,
            "next from the last tab must wrap to the first, then advance"
        );
    }

    #[test]
    fn arrow_keys_move_selection_via_the_shared_key_contract() {
        let mut tabs = Tabs::builder().tab_count(3).build();
        tabs.handle_key_down(Key::Right.as_str().unwrap());
        assert_eq!(tabs.selected(), 1);
        tabs.handle_key_down(Key::Left.as_str().unwrap());
        assert_eq!(tabs.selected(), 0);
    }

    #[test]
    fn home_and_end_jump_to_the_first_and_last_tab() {
        let mut tabs = Tabs::builder().tab_count(4).selected(1).build();
        tabs.handle_key_down("End");
        assert_eq!(tabs.selected(), 3);
        tabs.handle_key_down("Home");
        assert_eq!(tabs.selected(), 0);
    }

    #[test]
    fn disabled_tabs_ignores_every_mutation() {
        let mut tabs = Tabs::builder()
            .tab_count(3)
            .selected(1)
            .disabled(true)
            .build();
        tabs.select(2);
        tabs.handle_key_down("ArrowRight");
        assert_eq!(tabs.selected(), 1);
    }

    #[test]
    fn zero_tabs_never_panics() {
        let mut tabs = Tabs::builder().build();
        tabs.select_next();
        tabs.select_previous();
        tabs.select(5);
        assert_eq!(tabs.selected(), 0);
    }

    #[test]
    fn out_of_range_initial_selection_clamps_at_build() {
        let tabs = Tabs::builder().tab_count(3).selected(99).build();
        assert_eq!(tabs.selected(), 2);
    }

    #[test]
    fn on_change_fires_only_when_the_selection_actually_changes() {
        use std::cell::Cell;
        use std::rc::Rc;
        let calls = Rc::new(Cell::new(0));
        let calls_in = Rc::clone(&calls);
        let mut tabs = Tabs::builder()
            .tab_count(3)
            .on_change(move |_| calls_in.set(calls_in.get() + 1))
            .build();
        tabs.select(0);
        assert_eq!(calls.get(), 0);
        tabs.select(1);
        assert_eq!(calls.get(), 1);
    }

    #[test]
    fn focus_and_blur_track_focused_state() {
        let mut tabs = Tabs::builder().tab_count(3).build();
        assert!(!tabs.is_focused());
        tabs.focus();
        assert!(tabs.is_focused());
        tabs.blur();
        assert!(!tabs.is_focused());
    }
}
