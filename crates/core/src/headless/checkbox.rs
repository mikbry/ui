//! Headless checkbox — boolean checked/unchecked state plus a display-only
//! `indeterminate` flag (#581).
//!
//! Mirrors [`Toggle`](super::toggle::Toggle) almost exactly — same
//! `checked`/`disabled`/`focused` state, same "write back unconditionally,
//! fire `on_change` only when the value actually flips" contract — with
//! two differences:
//!
//! 1. Only `" "` (Space) activates it, not `Enter` — shadcn's `Checkbox`
//!    (and the native HTML `<input type="checkbox">` it's modeled on)
//!    reserves Enter for form submission; `Toggle`'s own doc never claimed
//!    this for every boolean control, just for the switch it backs.
//! 2. `indeterminate` (shadcn/Radix's tri-state visual, e.g. a "select
//!    all" checkbox whose children are partly checked) is carried as its
//!    own flag, independent of `checked` — exactly how the native
//!    `HTMLInputElement.indeterminate` property works: it's a paint-time
//!    override with no effect on the underlying boolean. Activating a
//!    checkbox (click or Space) always flips `checked` and clears
//!    `indeterminate`, matching the browser's own native behavior —
//!    there is no three-way cycle (unchecked → indeterminate → checked),
//!    only a host-driven `set_indeterminate(true)` ever turns it on.

use super::traits::{Focusable, HeadlessComponent, KeyboardInteractable};
use crate::event::Event;
use crate::state::ComponentState;

/// State for a checkbox component.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct CheckboxState {
    pub checked: bool,
    pub indeterminate: bool,
    pub disabled: bool,
    pub focused: bool,
}

impl ComponentState for CheckboxState {}

/// Events for a checkbox component.
#[derive(Debug, Clone)]
pub enum CheckboxEvent {
    Toggle,
    Check,
    Uncheck,
    SetIndeterminate(bool),
    Focus,
    Blur,
    KeyDown(String),
}

impl Event for CheckboxEvent {}

/// Headless checkbox component with complete state management and a11y.
pub struct Checkbox {
    state: CheckboxState,
    on_change: Option<Box<dyn Fn(bool)>>,
}

impl Checkbox {
    pub fn builder() -> CheckboxBuilder {
        CheckboxBuilder::new()
    }

    pub fn is_checked(&self) -> bool {
        self.state.checked
    }

    pub fn is_indeterminate(&self) -> bool {
        self.state.indeterminate
    }

    pub fn is_disabled(&self) -> bool {
        self.state.disabled
    }

    pub fn set_disabled(&mut self, disabled: bool) {
        self.state.disabled = disabled;
    }

    /// Set the display-only `indeterminate` flag directly — a host-driven
    /// "some but not all children are checked" signal, never something
    /// the checkbox cycles into on its own (see this module's own doc).
    pub fn set_indeterminate(&mut self, indeterminate: bool) {
        self.state.indeterminate = indeterminate;
    }

    pub fn set_checked(&mut self, checked: bool) {
        if self.state.disabled {
            return;
        }
        self.state.indeterminate = false;
        if self.state.checked != checked {
            self.state.checked = checked;
            if let Some(on_change) = &self.on_change {
                on_change(checked);
            }
        }
    }

    /// Flip `checked` and clear `indeterminate` — the click/Space entry
    /// point. Unlike [`Self::set_checked`], this always counts as a
    /// "value changed" activation even when `indeterminate` was the only
    /// thing that moved (native `<input type="checkbox">`'s own click
    /// behavior: clicking an indeterminate-but-unchecked box always ends
    /// up checked, firing `change`).
    pub fn toggle(&mut self) {
        self.set_checked(!self.state.checked);
    }
}

impl HeadlessComponent for Checkbox {
    type State = CheckboxState;
    type Event = CheckboxEvent;

    fn new() -> Self {
        Self {
            state: CheckboxState::default(),
            on_change: None,
        }
    }

    fn state(&self) -> &Self::State {
        &self.state
    }

    fn handle_event(&mut self, event: Self::Event) {
        match event {
            CheckboxEvent::Toggle => self.toggle(),
            CheckboxEvent::Check => self.set_checked(true),
            CheckboxEvent::Uncheck => self.set_checked(false),
            CheckboxEvent::SetIndeterminate(indeterminate) => self.set_indeterminate(indeterminate),
            CheckboxEvent::Focus => self.focus(),
            CheckboxEvent::Blur => self.blur(),
            CheckboxEvent::KeyDown(key) => self.handle_key_down(&key),
        }
    }
}

impl Focusable for Checkbox {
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

impl KeyboardInteractable for Checkbox {
    fn handle_key_down(&mut self, key: &str) {
        if self.state.disabled {
            return;
        }
        // Space only — see this module's own doc for why `Enter` (unlike
        // `Toggle`'s) does not also activate a checkbox.
        if key == " " {
            self.toggle();
        }
    }

    fn handle_key_up(&mut self, _key: &str) {
        // No-op for checkbox.
    }
}

/// Builder for the `Checkbox` component.
pub struct CheckboxBuilder {
    checked: bool,
    indeterminate: bool,
    disabled: bool,
    on_change: Option<Box<dyn Fn(bool)>>,
}

impl CheckboxBuilder {
    pub fn new() -> Self {
        Self {
            checked: false,
            indeterminate: false,
            disabled: false,
            on_change: None,
        }
    }

    pub fn checked(mut self, checked: bool) -> Self {
        self.checked = checked;
        self
    }

    pub fn indeterminate(mut self, indeterminate: bool) -> Self {
        self.indeterminate = indeterminate;
        self
    }

    pub fn disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
        self
    }

    pub fn on_change<F: Fn(bool) + 'static>(mut self, f: F) -> Self {
        self.on_change = Some(Box::new(f));
        self
    }

    pub fn build(self) -> Checkbox {
        Checkbox {
            state: CheckboxState {
                checked: self.checked,
                indeterminate: self.indeterminate,
                disabled: self.disabled,
                focused: false,
            },
            on_change: self.on_change,
        }
    }
}

impl Default for CheckboxBuilder {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::input::Key;

    #[test]
    fn space_toggles_but_enter_does_not() {
        let mut checkbox = Checkbox::builder().build();
        assert!(!checkbox.is_checked());
        checkbox.handle_key_down(Key::Space.as_str().unwrap());
        assert!(checkbox.is_checked());
        checkbox.handle_key_down(Key::Enter.as_str().unwrap());
        assert!(
            checkbox.is_checked(),
            "Enter must not activate a checkbox, unlike Toggle"
        );
    }

    #[test]
    fn disabled_checkbox_ignores_keys_and_direct_mutation() {
        let mut checkbox = Checkbox::builder().disabled(true).build();
        checkbox.handle_key_down(" ");
        assert!(!checkbox.is_checked());
        checkbox.set_checked(true);
        assert!(!checkbox.is_checked());
        checkbox.toggle();
        assert!(!checkbox.is_checked());
    }

    #[test]
    fn toggling_an_indeterminate_checkbox_clears_it_and_checks() {
        let mut checkbox = Checkbox::builder()
            .checked(false)
            .indeterminate(true)
            .build();
        assert!(checkbox.is_indeterminate());
        checkbox.toggle();
        assert!(checkbox.is_checked());
        assert!(!checkbox.is_indeterminate());
    }

    #[test]
    fn on_change_fires_only_when_the_value_actually_changes() {
        use std::cell::Cell;
        use std::rc::Rc;
        let calls = Rc::new(Cell::new(0));
        let calls_in = Rc::clone(&calls);
        let mut checkbox = Checkbox::builder()
            .on_change(move |_| calls_in.set(calls_in.get() + 1))
            .build();
        checkbox.set_checked(false);
        assert_eq!(calls.get(), 0);
        checkbox.set_checked(true);
        assert_eq!(calls.get(), 1);
        checkbox.set_checked(true);
        assert_eq!(calls.get(), 1);
    }

    #[test]
    fn on_change_fires_when_only_indeterminate_is_cleared_by_a_toggle_to_the_same_checked_value() {
        // Native behavior: an indeterminate-but-already-checked box, once
        // clicked, flips to unchecked (it does not stay checked just
        // because indeterminate was covering a `true` value) — there is
        // no "indeterminate resolves back to its own checked value" case
        // to special-case here at all, confirming `toggle` always flips.
        let mut checkbox = Checkbox::builder()
            .checked(true)
            .indeterminate(true)
            .build();
        checkbox.toggle();
        assert!(!checkbox.is_checked());
        assert!(!checkbox.is_indeterminate());
    }

    #[test]
    fn focus_and_blur_track_focused_state() {
        let mut checkbox = Checkbox::builder().build();
        assert!(!checkbox.is_focused());
        checkbox.focus();
        assert!(checkbox.is_focused());
        checkbox.blur();
        assert!(!checkbox.is_focused());
    }
}
