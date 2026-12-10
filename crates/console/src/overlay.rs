//! Console-side pieces of the shared overlay contract (#271):
//! [`to_core_key`] maps a `crossterm` key code into
//! [`mikui_core::input::Key`], and [`OverlayBinding`] keeps a headless
//! overlay component's own `PopoverState` and its
//! [`mikui_core::overlay::OverlayStack`] entry in sync.
//!
//! Not one of the five modules [`crate`]'s own doc comment lists
//! ([`crate::app`]/[`crate::renderer`]/[`crate::components`]/
//! [`crate::high_level`]/[`crate::prelude`]) — those are the bridge
//! crate's uniform dispatch surface; this is new, internal plumbing that
//! surface has no reason to know about, same reason `mikui-wgpu` keeps its
//! own analog ([`crate`]'s sibling crate's `input_router`/
//! `components::overlay_binding`) as dedicated modules rather than folding
//! them into its own `components`.
//!
//! `OverlayBinding` is simpler here than `mikui-wgpu`'s
//! `components::OverlayBinding`: console has no separate `InputRouter`-
//! equivalent making dismissal decisions on its own between events — the
//! run loop (`high_level::Mikui::run`) is the single decision point for
//! every key, so there is no "the stack dismissed something on its own,
//! go find out what" case to stash-and-drain. A caller always has the
//! popped [`mikui_core::overlay::OverlayEntry`] in hand already, right
//! where it decided to pop it.

use crossterm::event::KeyCode;
use mikui_core::geometry::Rect;
use mikui_core::input::Key;
use mikui_core::overlay::{DismissOn, OverlayEntry, OverlayStack};
use mikui_runtime::NodeId;

/// Maps a `crossterm` key code into the shared [`Key`] vocabulary —
/// `None` for a key this contract has no opinion on, the same selective
/// mapping `mikui-wgpu::input_router` does from
/// `winit::keyboard::PhysicalKey`.
pub fn to_core_key(code: KeyCode) -> Option<Key> {
    match code {
        KeyCode::Enter => Some(Key::Enter),
        KeyCode::Esc => Some(Key::Escape),
        KeyCode::Tab => Some(Key::Tab),
        KeyCode::Up => Some(Key::Up),
        KeyCode::Down => Some(Key::Down),
        KeyCode::Left => Some(Key::Left),
        KeyCode::Right => Some(Key::Right),
        KeyCode::Backspace => Some(Key::Backspace),
        KeyCode::Delete => Some(Key::Delete),
        KeyCode::Home => Some(Key::Home),
        KeyCode::End => Some(Key::End),
        KeyCode::PageUp => Some(Key::PageUp),
        KeyCode::PageDown => Some(Key::PageDown),
        KeyCode::Char(' ') => Some(Key::Space),
        KeyCode::Char(c) => Some(Key::Char(c)),
        _ => None,
    }
}

/// Binds one overlay's `NodeId`/trigger identity to an
/// [`OverlayStack`] — see the module doc for why this is simpler than
/// `mikui-wgpu`'s own `OverlayBinding`.
pub struct OverlayBinding {
    node: NodeId,
    trigger: NodeId,
}

impl OverlayBinding {
    pub fn new(node: NodeId, trigger: NodeId) -> Self {
        Self { node, trigger }
    }

    /// Pushes this overlay onto `stack` as a non-modal
    /// [`DismissOn::popover`] entry with this binding's trigger recorded
    /// — call this at the same point the caller opens its own headless
    /// state.
    pub fn open(&self, stack: &mut OverlayStack, rect: Rect, owned: Vec<NodeId>) {
        stack.push(OverlayEntry {
            node: self.node,
            rect,
            owned,
            dismiss: DismissOn::popover(),
            modal: false,
            trigger: Some(self.trigger),
        });
    }

    /// The trigger to restore focus/cursor to, if `popped` was this
    /// binding's own entry — call with whatever `stack.pop()` just
    /// returned. `None` when `popped` belongs to a different overlay
    /// (nothing of this binding's to react to).
    pub fn trigger_for(&self, popped: &OverlayEntry) -> Option<NodeId> {
        (popped.node == self.node).then(|| popped.trigger.unwrap_or(self.trigger))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use mikui_core::geometry::{Point, Size};
    use mikui_core::headless::{Dropdown, KeyboardInteractable};
    use mikui_core::menu_conformance::{
        run_menu_conformance, MenuFocus, MenuHarness, MenuObservation,
    };

    fn rect() -> Rect {
        Rect::new(Point::new(0.0, 0.0), Size::new(20.0, 3.0))
    }

    #[test]
    fn to_core_key_maps_every_key_the_conformance_script_sends() {
        assert_eq!(to_core_key(KeyCode::Enter), Some(Key::Enter));
        assert_eq!(to_core_key(KeyCode::Down), Some(Key::Down));
        assert_eq!(to_core_key(KeyCode::Esc), Some(Key::Escape));
    }

    #[test]
    fn open_pushes_a_popover_scoped_entry_with_the_trigger_recorded() {
        let mut stack = OverlayStack::new();
        let binding = OverlayBinding::new(NodeId::from_raw(1, 0), NodeId::from_raw(5, 0));
        binding.open(&mut stack, rect(), vec![]);
        assert_eq!(stack.top_node(), Some(NodeId::from_raw(1, 0)));
    }

    #[test]
    fn trigger_for_is_none_for_a_different_entrys_pop() {
        let binding = OverlayBinding::new(NodeId::from_raw(1, 0), NodeId::from_raw(5, 0));
        let other = OverlayEntry {
            node: NodeId::from_raw(2, 0),
            rect: rect(),
            owned: vec![],
            dismiss: DismissOn::popover(),
            modal: false,
            trigger: None,
        };
        assert_eq!(binding.trigger_for(&other), None);
    }

    /// Console's analog of `mikui-wgpu`'s `DropdownHarness` test — the
    /// real `OverlayStack` + `OverlayBinding` + `Dropdown` wiring, driven
    /// through `to_core_key`'s own mapping, satisfies the identical
    /// shared script. Console has no live-loop integration for
    /// `Dropdown`/`Select`/`Combobox` yet — like every backend, it can't:
    /// none of the three are a `NodeKind` the tree walker (here,
    /// `components::walk_tree`) can produce a `Selectable` for (#601) —
    /// so this proves the contract at the level that's actually buildable
    /// today, the same boundary `mikui-wgpu`'s own conformance test
    /// states.
    struct ConsoleMenuHarness {
        stack: OverlayStack,
        binding: OverlayBinding,
        dropdown: Dropdown,
        rect: Rect,
        fired: Vec<usize>,
        focus: MenuFocus,
        consumed: bool,
    }

    impl MenuHarness for ConsoleMenuHarness {
        fn press(&mut self, key: Key) {
            if !self.dropdown.is_open() {
                if key.is_activation() {
                    self.dropdown.open();
                    self.binding.open(&mut self.stack, self.rect, vec![]);
                    self.focus = MenuFocus::Item(self.dropdown.selected_index().unwrap_or(0));
                    self.consumed = true;
                } else {
                    self.consumed = false;
                }
                return;
            }

            if matches!(key, Key::Escape) {
                self.consumed = self.stack.escape_target().is_some();
                if let Some(popped) = self.stack.pop() {
                    if self.binding.trigger_for(&popped).is_some() {
                        self.dropdown.close();
                        self.focus = MenuFocus::Trigger;
                    }
                }
                return;
            }

            // An open overlay owns every other key too — console's
            // analog of `mikui-wgpu::InputRouter::decide_key_press`'s own
            // blanket "an open overlay owns every key" check.
            self.consumed = true;
            let fired_before = self.fired.clone();
            if let Some(key_str) = key.as_str() {
                self.dropdown.handle_key_down(key_str);
            }
            if self.dropdown.is_open() {
                self.focus = MenuFocus::Item(self.dropdown.selected_index().unwrap_or(0));
                return;
            }
            // confirm closed it on its own — pop the now-stale stack entry.
            self.stack.pop();
            if key.is_activation() {
                if let Some(index) = self.dropdown.selected_index() {
                    let mut fired = fired_before;
                    fired.push(index);
                    self.fired = fired;
                }
            }
            self.focus = MenuFocus::Trigger;
        }

        fn observe(&self) -> MenuObservation {
            MenuObservation {
                open: self.dropdown.is_open(),
                highlighted: if self.dropdown.is_open() {
                    self.dropdown.selected_index()
                } else {
                    None
                },
                fired: self.fired.clone(),
                focus: self.focus,
                consumed: self.consumed,
            }
        }
    }

    #[test]
    fn dropdown_wired_through_overlay_stack_satisfies_the_shared_menu_conformance_script() {
        let dropdown = Dropdown::builder()
            .item("First")
            .item_disabled("Second")
            .item("Third")
            .build();
        let mut harness = ConsoleMenuHarness {
            stack: OverlayStack::new(),
            binding: OverlayBinding::new(NodeId::from_raw(100, 0), NodeId::from_raw(99, 0)),
            dropdown,
            rect: rect(),
            fired: Vec::new(),
            focus: MenuFocus::Trigger,
            consumed: false,
        };
        run_menu_conformance(&mut harness);
    }
}
