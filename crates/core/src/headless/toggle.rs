use super::traits::{Focusable, HeadlessComponent, KeyboardInteractable};
use crate::event::Event;
use crate::state::ComponentState;

/// State for a toggle component
#[derive(Debug, Clone, Default)]
pub struct ToggleState {
    pub checked: bool,
    pub disabled: bool,
    pub focused: bool,
}

impl ComponentState for ToggleState {}

/// Events for toggle component
#[derive(Debug, Clone)]
pub enum ToggleEvent {
    Toggle,
    Check,
    Uncheck,
    Focus,
    Blur,
    KeyDown(String),
}

impl Event for ToggleEvent {}

/// Headless toggle component with complete state management and a11y
pub struct Toggle {
    state: ToggleState,
    on_change: Option<Box<dyn Fn(bool)>>,
}

impl Toggle {
    pub fn builder() -> ToggleBuilder {
        ToggleBuilder::new()
    }

    pub fn is_checked(&self) -> bool {
        self.state.checked
    }

    pub fn set_checked(&mut self, checked: bool) {
        if self.state.disabled {
            return;
        }

        if self.state.checked != checked {
            self.state.checked = checked;
            if let Some(on_change) = &self.on_change {
                on_change(checked);
            }
        }
    }

    pub fn toggle(&mut self) {
        self.set_checked(!self.state.checked);
    }

    pub fn is_disabled(&self) -> bool {
        self.state.disabled
    }

    pub fn set_disabled(&mut self, disabled: bool) {
        self.state.disabled = disabled;
    }
}

impl HeadlessComponent for Toggle {
    type State = ToggleState;
    type Event = ToggleEvent;

    fn new() -> Self {
        Self {
            state: ToggleState::default(),
            on_change: None,
        }
    }

    fn state(&self) -> &Self::State {
        &self.state
    }

    fn handle_event(&mut self, event: Self::Event) {
        match event {
            ToggleEvent::Toggle => self.toggle(),
            ToggleEvent::Check => self.set_checked(true),
            ToggleEvent::Uncheck => self.set_checked(false),
            ToggleEvent::Focus => self.focus(),
            ToggleEvent::Blur => self.blur(),
            ToggleEvent::KeyDown(key) => self.handle_key_down(&key),
        }
    }
}

impl Focusable for Toggle {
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

impl KeyboardInteractable for Toggle {
    fn handle_key_down(&mut self, key: &str) {
        if self.state.disabled {
            return;
        }

        match key {
            " " | "Enter" => self.toggle(),
            _ => {}
        }
    }

    fn handle_key_up(&mut self, _key: &str) {
        // No-op for toggle
    }
}

/// Builder for Toggle component
pub struct ToggleBuilder {
    checked: bool,
    disabled: bool,
    on_change: Option<Box<dyn Fn(bool)>>,
}

impl ToggleBuilder {
    pub fn new() -> Self {
        Self {
            checked: false,
            disabled: false,
            on_change: None,
        }
    }

    pub fn checked(mut self, checked: bool) -> Self {
        self.checked = checked;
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

    pub fn build(self) -> Toggle {
        Toggle {
            state: ToggleState {
                checked: self.checked,
                disabled: self.disabled,
                focused: false,
            },
            on_change: self.on_change,
        }
    }
}

impl Default for ToggleBuilder {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::input::Key;

    #[test]
    fn space_and_enter_both_toggle() {
        let mut toggle = Toggle::builder().build();
        assert!(!toggle.is_checked());
        toggle.handle_key_down(Key::Space.as_str().unwrap());
        assert!(toggle.is_checked());
        toggle.handle_key_down(Key::Enter.as_str().unwrap());
        assert!(!toggle.is_checked());
    }

    #[test]
    fn immediate_callers_toggle_on_each_key_down_and_never_on_key_up() {
        use std::cell::RefCell;
        use std::rc::Rc;

        for key in ["Enter", " "] {
            let seen = Rc::new(RefCell::new(Vec::new()));
            let seen_in = Rc::clone(&seen);
            let mut toggle = Toggle::builder()
                .on_change(move |checked| seen_in.borrow_mut().push(checked))
                .build();

            toggle.handle_key_up(key);
            assert!(!toggle.is_checked());
            assert!(seen.borrow().is_empty());

            toggle.handle_key_down(key);
            assert!(toggle.is_checked());
            assert_eq!(*seen.borrow(), vec![true]);

            // This API has no repeat flag. Native/canvas must suppress
            // repeats before dispatch, without changing direct callers.
            toggle.handle_key_down(key);
            assert!(!toggle.is_checked());
            assert_eq!(*seen.borrow(), vec![true, false]);

            toggle.handle_key_up(key);
            assert!(!toggle.is_checked());
            assert_eq!(*seen.borrow(), vec![true, false]);
        }
    }

    #[test]
    fn other_keys_do_not_toggle() {
        let mut toggle = Toggle::builder().build();
        toggle.handle_key_down("Tab");
        assert!(!toggle.is_checked());
    }

    #[test]
    fn disabled_toggle_ignores_keys_and_direct_mutation() {
        let mut toggle = Toggle::builder().disabled(true).build();
        toggle.handle_key_down(" ");
        assert!(!toggle.is_checked());
        toggle.set_checked(true);
        assert!(!toggle.is_checked());
        toggle.toggle();
        assert!(!toggle.is_checked());
    }

    #[test]
    fn on_change_fires_only_when_the_value_actually_changes() {
        use std::cell::Cell;
        use std::rc::Rc;
        let calls = Rc::new(Cell::new(0));
        let calls_in = Rc::clone(&calls);
        let mut toggle = Toggle::builder()
            .on_change(move |_| calls_in.set(calls_in.get() + 1))
            .build();
        toggle.set_checked(false); // already false — no-op.
        assert_eq!(calls.get(), 0);
        toggle.set_checked(true);
        assert_eq!(calls.get(), 1);
        toggle.set_checked(true); // already true — no-op.
        assert_eq!(calls.get(), 1);
    }

    #[test]
    fn focus_and_blur_track_focused_state() {
        let mut toggle = Toggle::builder().build();
        assert!(!toggle.is_focused());
        toggle.focus();
        assert!(toggle.is_focused());
        toggle.blur();
        assert!(!toggle.is_focused());
    }
}
