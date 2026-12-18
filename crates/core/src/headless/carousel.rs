//! Manual single-slide navigation. No timers, gestures or host focus management.
//! Hosts project only the selected slide and its focusable descendants. Route
//! keys from the navigation surface itself; descendant editing keys bypass it.
use super::{Focusable, HeadlessComponent, KeyboardInteractable};
use crate::{event::Event, state::State};

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum CarouselOrientation {
    #[default]
    Horizontal,
    Vertical,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CarouselState {
    /// Zero-based index, absent when there are no slides.
    pub selected: Option<usize>,
    pub slide_count: usize,
    pub looping: bool,
    pub orientation: CarouselOrientation,
    pub disabled: bool,
    /// Navigation surface focus, not descendant focus.
    pub focused: bool,
}
impl State for CarouselState {}

#[derive(Debug, Clone)]
pub enum CarouselEvent {
    Select(usize),
    Next,
    Previous,
    Focus,
    Blur,
    KeyDown(String),
}
impl Event for CarouselEvent {}

pub struct Carousel {
    state: CarouselState,
    on_change: Option<Box<dyn Fn(Option<usize>)>>,
}
impl Carousel {
    pub fn builder() -> CarouselBuilder {
        CarouselBuilder::default()
    }
    /// Swap the change callback, returning the previous one. Hosts that must
    /// notify after releasing their own state (the browser projections) take
    /// the callback out and re-deliver its values once that state is released.
    pub fn replace_on_change(
        &mut self,
        handler: Option<Box<dyn Fn(Option<usize>)>>,
    ) -> Option<Box<dyn Fn(Option<usize>)>> {
        std::mem::replace(&mut self.on_change, handler)
    }
    pub fn selected(&self) -> Option<usize> {
        self.state.selected
    }
    pub fn slide_count(&self) -> usize {
        self.state.slide_count
    }
    pub fn is_disabled(&self) -> bool {
        self.state.disabled
    }
    pub fn set_disabled(&mut self, disabled: bool) {
        self.state.disabled = disabled;
    }
    pub fn can_next(&self) -> bool {
        !self.state.disabled
            && self.state.selected.is_some_and(|i| {
                self.state.slide_count > 1 && (self.state.looping || i < self.state.slide_count - 1)
            })
    }
    pub fn can_previous(&self) -> bool {
        !self.state.disabled
            && self
                .state
                .selected
                .is_some_and(|i| self.state.slide_count > 1 && (self.state.looping || i > 0))
    }
    fn update(&mut self, selected: Option<usize>) {
        if self.state.selected != selected {
            self.state.selected = selected;
            if let Some(handler) = &self.on_change {
                handler(selected);
            }
        }
    }
    /// Preserve selection when possible, clamp after removal. Structural
    /// updates also work while disabled. Notify only when selection changes.
    pub fn set_slide_count(&mut self, count: usize) {
        self.state.slide_count = count;
        self.update(if count == 0 {
            None
        } else {
            Some(self.selected().unwrap_or(0).min(count - 1))
        });
    }
    /// Clamp an out-of-range request to the last slide.
    pub fn select(&mut self, index: usize) {
        if !self.state.disabled && self.state.slide_count > 0 {
            self.update(Some(index.min(self.state.slide_count - 1)));
        }
    }
    pub fn next(&mut self) {
        if self.can_next() {
            let i = self.selected().unwrap();
            self.select(if i == self.state.slide_count - 1 {
                0
            } else {
                i + 1
            });
        }
    }
    pub fn previous(&mut self) {
        if self.can_previous() {
            let i = self.selected().unwrap();
            self.select(if i == 0 {
                self.state.slide_count - 1
            } else {
                i - 1
            });
        }
    }
    /// Recognized keys are consumed even at a clamped boundary. Tab, activation
    /// keys and the other axis remain host-owned. Requires navigation focus.
    pub fn navigation_key(&mut self, key: &str) -> bool {
        if !self.is_focused() || self.state.disabled || self.selected().is_none() {
            return false;
        }
        match (self.state.orientation, key) {
            (CarouselOrientation::Horizontal, "ArrowRight")
            | (CarouselOrientation::Vertical, "ArrowDown") => self.next(),
            (CarouselOrientation::Horizontal, "ArrowLeft")
            | (CarouselOrientation::Vertical, "ArrowUp") => self.previous(),
            (_, "Home") => self.select(0),
            (_, "End") => self.select(self.state.slide_count - 1),
            _ => return false,
        }
        true
    }
}
impl HeadlessComponent for Carousel {
    type State = CarouselState;
    type Event = CarouselEvent;
    fn new() -> Self {
        Self::builder().build()
    }
    fn state(&self) -> &CarouselState {
        &self.state
    }
    fn handle_event(&mut self, event: CarouselEvent) {
        match event {
            CarouselEvent::Select(i) => self.select(i),
            CarouselEvent::Next => self.next(),
            CarouselEvent::Previous => self.previous(),
            CarouselEvent::Focus => self.focus(),
            CarouselEvent::Blur => self.blur(),
            CarouselEvent::KeyDown(key) => self.handle_key_down(&key),
        }
    }
}
impl Focusable for Carousel {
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
impl KeyboardInteractable for Carousel {
    fn handle_key_down(&mut self, key: &str) {
        self.navigation_key(key);
    }
    fn handle_key_up(&mut self, _key: &str) {}
}

#[derive(Default)]
pub struct CarouselBuilder {
    slide_count: usize,
    selected: usize,
    looping: bool,
    orientation: CarouselOrientation,
    disabled: bool,
    on_change: Option<Box<dyn Fn(Option<usize>)>>,
}
impl CarouselBuilder {
    pub fn new() -> Self {
        Self::default()
    }
    pub fn slide_count(mut self, count: usize) -> Self {
        self.slide_count = count;
        self
    }
    pub fn selected(mut self, index: usize) -> Self {
        self.selected = index;
        self
    }
    pub fn looping(mut self, looping: bool) -> Self {
        self.looping = looping;
        self
    }
    pub fn orientation(mut self, orientation: CarouselOrientation) -> Self {
        self.orientation = orientation;
        self
    }
    pub fn disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
        self
    }
    pub fn on_change(mut self, handler: impl Fn(Option<usize>) + 'static) -> Self {
        self.on_change = Some(Box::new(handler));
        self
    }
    pub fn build(self) -> Carousel {
        Carousel {
            state: CarouselState {
                selected: if self.slide_count == 0 {
                    None
                } else {
                    Some(self.selected.min(self.slide_count - 1))
                },
                slide_count: self.slide_count,
                looping: self.looping,
                orientation: self.orientation,
                disabled: self.disabled,
                focused: false,
            },
            on_change: self.on_change,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{cell::RefCell, rc::Rc};

    #[test]
    fn keyboard_requires_navigation_focus_and_preserves_host_keys() {
        let mut c = Carousel::builder().slide_count(3).build();
        assert!(!c.navigation_key("ArrowRight"));
        c.focus();
        for key in [
            "Tab",
            "Shift+Tab",
            "Enter",
            " ",
            "ArrowDown",
            "ArrowUp",
            "Escape",
        ] {
            assert!(!c.navigation_key(key));
        }
        assert_eq!(c.selected(), Some(0));
        assert!(c.navigation_key("ArrowLeft"));
        assert_eq!(c.selected(), Some(0));
        c.handle_event(CarouselEvent::KeyDown("ArrowRight".into()));
        assert_eq!(c.selected(), Some(1));
        c.handle_key_up("ArrowRight");
        assert_eq!(c.selected(), Some(1));
        c.handle_key_down("End");
        assert_eq!(c.selected(), Some(2));
        assert!(!c.can_next());
        c.handle_key_down("Home");
        assert_eq!(c.selected(), Some(0));
        c.blur();
        c.handle_key_down("End");
        assert_eq!(c.selected(), Some(0));
    }

    #[test]
    fn vertical_keys_loop_and_disabled_actions_respect_boundaries() {
        let mut c = Carousel::builder()
            .slide_count(3)
            .looping(true)
            .orientation(CarouselOrientation::Vertical)
            .build();
        c.focus();
        assert!(!c.navigation_key("ArrowRight"));
        c.handle_key_down("ArrowUp");
        assert_eq!(c.selected(), Some(2));
        c.handle_key_down("ArrowDown");
        assert_eq!(c.selected(), Some(0));
        c.set_disabled(true);
        assert!(!c.can_next());
        assert!(!c.can_previous());
        assert!(!c.navigation_key("End"));
        c.next();
        c.previous();
        c.select(2);
        assert_eq!(c.selected(), Some(0));
        c.set_disabled(false);
        c.next();
        assert_eq!(c.selected(), Some(1));
        assert!(c.is_focused());
    }

    #[test]
    fn selection_notifications_and_resize_are_normalized() {
        let calls = Rc::new(RefCell::new(Vec::new()));
        let output = calls.clone();
        let mut c = Carousel::builder()
            .slide_count(3)
            .selected(usize::MAX)
            .on_change(move |i| output.borrow_mut().push(i))
            .build();
        assert!(calls.borrow().is_empty());
        c.next();
        c.select(usize::MAX);
        c.previous();
        c.set_disabled(true);
        c.set_slide_count(1);
        c.set_slide_count(0);
        c.set_slide_count(0);
        c.set_slide_count(2);
        assert_eq!(*calls.borrow(), [Some(1), Some(0), None, Some(0)]);
    }

    #[test]
    fn empty_single_and_extreme_counts_do_not_overflow() {
        for count in [0, 1, usize::MAX] {
            let mut c = Carousel::builder()
                .slide_count(count)
                .selected(usize::MAX)
                .looping(true)
                .build();
            c.focus();
            c.next();
            c.previous();
            c.select(usize::MAX);
            assert_eq!(c.selected(), count.checked_sub(1));
            assert_eq!(c.can_next(), count > 1);
            assert_eq!(c.can_previous(), count > 1);
        }
    }
}
