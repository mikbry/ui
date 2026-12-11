//! Headless select — a disclosure trigger plus a listbox of
//! mutually-exclusive options, exactly one of which is selected (#581's
//! last component). Structurally a combination of two things this module
//! already has: [`Tabs`](super::tabs::Tabs)'s "always has a selection"
//! shape, and [`MenuList`](super::menu_list::MenuList)'s wrapping
//! up/down navigation — plus one new axis neither of those needs: an
//! `open`/`closed` disclosure state, since unlike a `Tabs` bar or a
//! `MenuList`, a `Select`'s option list isn't shown at all until the
//! trigger is activated.
//!
//! `highlighted` (which option the keyboard cursor is on *while open*) is
//! deliberately a separate field from `selected` (the committed value):
//! opening a closed select seeds `highlighted` from `selected`, arrow
//! keys move only `highlighted` while open, and `confirm`/click commits
//! `highlighted` into `selected` and closes — exactly the native
//! `<select>`/W3C APG "Listbox" combo-box contract, where browsing the
//! open list previews nothing until Enter/click lands.
//!
//! Mirrors every other headless component here: logic-only, identical
//! across every backend. A backend's render layer reads [`Select::open`]/
//! [`Select::selected`]/[`Select::highlighted`] each frame and draws the
//! trigger (plus the option list, only while open) accordingly.

use super::traits::{Focusable, HeadlessComponent, KeyboardInteractable};
use crate::event::Event;
use crate::state::State;

/// State for a select component.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SelectState {
    pub open: bool,
    pub selected: usize,
    pub highlighted: usize,
    pub option_count: usize,
    pub disabled: bool,
    pub focused: bool,
}

impl State for SelectState {}

/// Events for a select component.
#[derive(Debug, Clone)]
pub enum SelectEvent {
    Open,
    Close,
    Toggle,
    Confirm,
    HighlightNext,
    HighlightPrevious,
    HighlightFirst,
    HighlightLast,
    Focus,
    Blur,
    KeyDown(String),
}

impl Event for SelectEvent {}

/// Headless select component with complete state management.
pub struct Select {
    state: SelectState,
    on_change: Option<Box<dyn Fn(usize)>>,
}

impl Select {
    pub fn builder() -> SelectBuilder {
        SelectBuilder::new()
    }

    pub fn is_open(&self) -> bool {
        self.state.open
    }

    pub fn selected(&self) -> usize {
        self.state.selected
    }

    /// The option the keyboard cursor is on while [`Self::is_open`] —
    /// meaningless (and not read by any backend) while closed. See this
    /// module's own doc for why it's tracked separately from `selected`.
    pub fn highlighted(&self) -> usize {
        self.state.highlighted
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

    /// Opens the list, seeding `highlighted` from the current `selected`
    /// — no-op while disabled, already open, or empty.
    pub fn open(&mut self) {
        if self.state.disabled || self.state.open || self.state.option_count == 0 {
            return;
        }
        self.state.open = true;
        self.state.highlighted = self.state.selected;
    }

    /// Closes the list without committing `highlighted` — the Escape
    /// entry point. No-op while already closed.
    pub fn close(&mut self) {
        self.state.open = false;
    }

    pub fn toggle(&mut self) {
        if self.state.open {
            self.close();
        } else {
            self.open();
        }
    }

    /// Commits `highlighted` into `selected` and closes — the Enter/
    /// Space-while-open and click-an-option entry point. Fires
    /// `on_change` only when the committed value actually differs from
    /// the previous `selected` (the same "write back always, fire only on
    /// real change" contract every other #580/#581 component here
    /// follows). No-op while closed or disabled.
    pub fn confirm(&mut self) {
        if self.state.disabled || !self.state.open {
            return;
        }
        let changed = self.state.selected != self.state.highlighted;
        self.state.selected = self.state.highlighted;
        self.state.open = false;
        if changed {
            if let Some(on_change) = &self.on_change {
                on_change(self.state.selected);
            }
        }
    }

    /// Commits `index` directly and closes — the click-an-option entry
    /// point, where there's no separate highlight-then-confirm gesture
    /// to replay (unlike [`Self::confirm`], this works whether or not
    /// the list is currently open, and ignores — rather than requiring —
    /// the live `highlighted` cursor). Clamped the same way
    /// [`SelectBuilder::build`]'s initial `selected` is. Fires
    /// `on_change` only on an actual change, same as [`Self::confirm`].
    /// No-op while disabled or empty.
    pub fn select(&mut self, index: usize) {
        if self.state.disabled || self.state.option_count == 0 {
            return;
        }
        let index = index.min(self.state.option_count - 1);
        let changed = self.state.selected != index;
        self.state.selected = index;
        self.state.highlighted = index;
        self.state.open = false;
        if changed {
            if let Some(on_change) = &self.on_change {
                on_change(self.state.selected);
            }
        }
    }

    /// Moves the highlight to the next option, **wrapping** past the
    /// last back to the first — matching
    /// [`MenuList::move_down`](super::menu_list::MenuList::move_down)'s
    /// own wrap, not `SegmentedSelect`'s clamp. No-op while closed,
    /// disabled, or empty.
    pub fn highlight_next(&mut self) {
        if self.state.disabled || !self.state.open || self.state.option_count == 0 {
            return;
        }
        self.state.highlighted = (self.state.highlighted + 1) % self.state.option_count;
    }

    /// Moves the highlight to the previous option, wrapping past the
    /// first back to the last (see [`Self::highlight_next`]).
    pub fn highlight_previous(&mut self) {
        if self.state.disabled || !self.state.open || self.state.option_count == 0 {
            return;
        }
        self.state.highlighted =
            (self.state.highlighted + self.state.option_count - 1) % self.state.option_count;
    }

    pub fn highlight_first(&mut self) {
        if self.state.disabled || !self.state.open || self.state.option_count == 0 {
            return;
        }
        self.state.highlighted = 0;
    }

    pub fn highlight_last(&mut self) {
        if self.state.disabled || !self.state.open || self.state.option_count == 0 {
            return;
        }
        self.state.highlighted = self.state.option_count - 1;
    }
}

impl HeadlessComponent for Select {
    type State = SelectState;
    type Event = SelectEvent;

    fn new() -> Self {
        Self {
            state: SelectState {
                open: false,
                selected: 0,
                highlighted: 0,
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
            SelectEvent::Open => self.open(),
            SelectEvent::Close => self.close(),
            SelectEvent::Toggle => self.toggle(),
            SelectEvent::Confirm => self.confirm(),
            SelectEvent::HighlightNext => self.highlight_next(),
            SelectEvent::HighlightPrevious => self.highlight_previous(),
            SelectEvent::HighlightFirst => self.highlight_first(),
            SelectEvent::HighlightLast => self.highlight_last(),
            SelectEvent::Focus => self.focus(),
            SelectEvent::Blur => self.blur(),
            SelectEvent::KeyDown(key) => self.handle_key_down(&key),
        }
    }
}

impl Focusable for Select {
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

/// `Enter`/`" "` opens a closed select or confirms an open one (the
/// native `<select>`/W3C APG "Listbox" combo-box contract); `Escape`
/// closes without committing; `ArrowDown`/`ArrowUp` open a closed select
/// (seeded at the current selection) or move the highlight within an
/// open one; `Home`/`End` jump the highlight while open. Also the
/// gamepad hook: a future dpad-to-action mapping (#203) calls the same
/// `highlight_next`/`highlight_previous`/`confirm` methods this match arm
/// does.
impl KeyboardInteractable for Select {
    fn handle_key_down(&mut self, key: &str) {
        if self.state.disabled {
            return;
        }

        match key {
            "Enter" | " " => {
                if self.state.open {
                    self.confirm();
                } else {
                    self.open();
                }
            }
            "Escape" => self.close(),
            "ArrowDown" => {
                if self.state.open {
                    self.highlight_next();
                } else {
                    self.open();
                }
            }
            "ArrowUp" => {
                if self.state.open {
                    self.highlight_previous();
                } else {
                    self.open();
                }
            }
            "Home" => self.highlight_first(),
            "End" => self.highlight_last(),
            _ => {}
        }
    }

    fn handle_key_up(&mut self, _key: &str) {
        // No-op for select.
    }
}

/// Builder for the `Select` component.
pub struct SelectBuilder {
    option_count: usize,
    selected: usize,
    open: bool,
    highlighted: Option<usize>,
    disabled: bool,
    on_change: Option<Box<dyn Fn(usize)>>,
}

impl SelectBuilder {
    pub fn new() -> Self {
        Self {
            option_count: 0,
            selected: 0,
            open: false,
            highlighted: None,
            disabled: false,
            on_change: None,
        }
    }

    pub fn option_count(mut self, option_count: usize) -> Self {
        self.option_count = option_count;
        self
    }

    pub fn selected(mut self, selected: usize) -> Self {
        self.selected = selected;
        self
    }

    /// Seeds the live `open` flag — unlike every other field here, this
    /// has no "construction-time default" meaning (nobody builds a
    /// `Select` that starts open); it exists only so a backend's
    /// write-back entry point (e.g. `mikui_core::components::select::
    /// activate_with`) can round-trip the *persisted* `open`/
    /// [`Self::highlighted`] state it reads off a node's props back into
    /// a fresh transient `Select` before replaying a mutation against it
    /// — see that function's own doc.
    pub fn open(mut self, open: bool) -> Self {
        self.open = open;
        self
    }

    /// Seeds the live `highlighted` cursor (see [`Self::open`]'s own
    /// doc). Defaults to `selected` when never called, matching
    /// [`Select::open`]'s own "seed from the current selection" rule.
    pub fn highlighted(mut self, highlighted: usize) -> Self {
        self.highlighted = Some(highlighted);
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
    /// (and `highlighted`, if set) into `0..option_count` rather than
    /// leaving either dangling — same contract as `TabsBuilder::build`/
    /// `SegmentedSelectBuilder::build`.
    pub fn build(self) -> Select {
        let selected = if self.option_count == 0 {
            0
        } else {
            self.selected.min(self.option_count - 1)
        };
        let highlighted = match self.highlighted {
            Some(h) if self.option_count > 0 => h.min(self.option_count - 1),
            _ => selected,
        };
        Select {
            state: SelectState {
                open: self.open,
                selected,
                highlighted,
                option_count: self.option_count,
                disabled: self.disabled,
                focused: false,
            },
            on_change: self.on_change,
        }
    }
}

impl Default for SelectBuilder {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::input::Key;

    #[test]
    fn opening_seeds_the_highlight_from_the_current_selection() {
        let mut select = Select::builder().option_count(3).selected(2).build();
        assert!(!select.is_open());
        select.open();
        assert!(select.is_open());
        assert_eq!(select.highlighted(), 2);
    }

    #[test]
    fn confirm_commits_the_highlight_and_closes() {
        let mut select = Select::builder().option_count(3).selected(0).build();
        select.open();
        select.highlight_next();
        select.highlight_next();
        assert_eq!(select.highlighted(), 2);
        select.confirm();
        assert!(!select.is_open());
        assert_eq!(select.selected(), 2);
    }

    #[test]
    fn select_commits_an_index_directly_whether_open_or_closed() {
        let mut select = Select::builder().option_count(3).selected(0).build();
        assert!(!select.is_open());
        select.select(2);
        assert_eq!(select.selected(), 2);
        assert!(!select.is_open());

        select.open();
        select.select(1);
        assert_eq!(select.selected(), 1);
        assert!(!select.is_open(), "select(index) must close the list too");
    }

    #[test]
    fn escape_closes_without_committing_the_highlight() {
        let mut select = Select::builder().option_count(3).selected(0).build();
        select.open();
        select.highlight_next();
        select.close();
        assert!(!select.is_open());
        assert_eq!(
            select.selected(),
            0,
            "closing must not commit the highlight"
        );
    }

    #[test]
    fn highlight_next_and_previous_wrap_at_the_ends_while_open() {
        let mut select = Select::builder().option_count(3).selected(0).build();
        select.open();
        select.highlight_previous();
        assert_eq!(
            select.highlighted(),
            2,
            "previous from the first option must wrap to the last"
        );
        select.highlight_next();
        select.highlight_next();
        assert_eq!(
            select.highlighted(),
            1,
            "next from the last option must wrap to the first, then advance"
        );
    }

    #[test]
    fn highlighting_while_closed_is_a_no_op() {
        let mut select = Select::builder().option_count(3).selected(0).build();
        select.highlight_next();
        assert_eq!(select.highlighted(), 0);
        assert!(!select.is_open());
    }

    #[test]
    fn arrow_down_opens_a_closed_select_seeded_at_the_current_selection() {
        let mut select = Select::builder().option_count(3).selected(1).build();
        select.handle_key_down(Key::Down.as_str().unwrap());
        assert!(select.is_open());
        assert_eq!(
            select.highlighted(),
            1,
            "opening via ArrowDown must not itself move the highlight"
        );
    }

    #[test]
    fn enter_opens_then_confirms_via_the_shared_key_contract() {
        let mut select = Select::builder().option_count(3).build();
        select.handle_key_down(Key::Enter.as_str().unwrap());
        assert!(select.is_open());
        select.handle_key_down(Key::Down.as_str().unwrap());
        select.handle_key_down(Key::Enter.as_str().unwrap());
        assert!(!select.is_open());
        assert_eq!(select.selected(), 1);
    }

    #[test]
    fn home_and_end_jump_the_highlight_while_open() {
        let mut select = Select::builder().option_count(4).selected(1).build();
        select.open();
        select.handle_key_down("End");
        assert_eq!(select.highlighted(), 3);
        select.handle_key_down("Home");
        assert_eq!(select.highlighted(), 0);
    }

    #[test]
    fn disabled_select_ignores_every_mutation() {
        let mut select = Select::builder()
            .option_count(3)
            .selected(0)
            .disabled(true)
            .build();
        select.open();
        select.handle_key_down("ArrowDown");
        assert!(!select.is_open());
        assert_eq!(select.selected(), 0);
    }

    #[test]
    fn zero_options_never_panics() {
        let mut select = Select::builder().build();
        select.open();
        select.highlight_next();
        select.confirm();
        assert!(!select.is_open());
        assert_eq!(select.selected(), 0);
    }

    #[test]
    fn out_of_range_initial_selection_clamps_at_build() {
        let select = Select::builder().option_count(3).selected(99).build();
        assert_eq!(select.selected(), 2);
    }

    #[test]
    fn on_change_fires_only_when_the_committed_value_actually_changes() {
        use std::cell::Cell;
        use std::rc::Rc;
        let calls = Rc::new(Cell::new(0));
        let calls_in = Rc::clone(&calls);
        let mut select = Select::builder()
            .option_count(3)
            .on_change(move |_| calls_in.set(calls_in.get() + 1))
            .build();
        select.open();
        select.confirm();
        assert_eq!(calls.get(), 0, "confirming the same option must not fire");
        select.open();
        select.highlight_next();
        select.confirm();
        assert_eq!(calls.get(), 1);
    }

    #[test]
    fn focus_and_blur_track_focused_state() {
        let mut select = Select::builder().option_count(3).build();
        assert!(!select.is_focused());
        select.focus();
        assert!(select.is_focused());
        select.blur();
        assert!(!select.is_focused());
    }
}
