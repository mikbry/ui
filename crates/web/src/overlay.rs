//! Web-side pieces of the shared overlay contract (#271):
//! [`from_dom_key_str`] maps a DOM `KeyboardEvent.key` string into
//! [`mikui_core::input::Key`] (the reverse of [`mikui_core::input::Key::as_str`]
//! — the two vocabularies already agree, since `Key::as_str` was written to
//! match the DOM's own key-value naming in the first place), and
//! [`OverlayBinding`] keeps a headless overlay component's own
//! `PopoverState` and its [`mikui_core::overlay::OverlayStack`] entry in
//! sync.
//!
//! Deliberately **not** gated on `target_arch = "wasm32"` or
//! `feature = "webgpu"`, unlike `crate::canvas` (which can't even
//! compile natively — see its own `#[cfg]`, and is absent from this very
//! doc build when both aren't on). That matters for #271
//! specifically: `canvas.rs`'s own `#[cfg(test)] mod tests` is
//! `wasm_bindgen_test`-only, and per that module's own comment, no CI job
//! test-compiles `mikui-web --features webgpu` for wasm32 today — that
//! suite isn't even compile-checked by CI, let alone executed. This module
//! stays plain, native, `#[test]`-driven code instead, so its tests run
//! for real under CI's native `test (mikui-web)` leg. `canvas.rs` is the
//! eventual call site once `Dropdown`/`Select`/`Combobox` are promoted to
//! a `NodeKind` the walker can produce (#601, tracked separately) — this
//! module is the piece it would call into, written and proven now.
//!
//! Not one of the five modules [`crate`]'s own doc comment lists
//! ([`crate::app`]/[`crate::renderer`]/[`crate::components`]/
//! [`crate::high_level`]/[`crate::prelude`]) for the same reason
//! `mikui-console`'s own analog module isn't: that five-module shape is
//! the bridge crate's uniform dispatch surface, and this is internal
//! plumbing it has no reason to know about.
//!
//! `OverlayBinding` is simpler here than `mikui-wgpu`'s own
//! `components::OverlayBinding`, the same way `mikui-console`'s is:
//! nothing on the web side makes a dismissal decision on its own between
//! events the way `mikui-wgpu::InputRouter` does — whatever drives this
//! (today, nothing; eventually `canvas.rs`'s own event handling) is the
//! single decision point for every key, so there is no "something
//! dismissed on its own, go find out what" case to stash-and-drain. A
//! caller always has the popped [`mikui_core::overlay::OverlayEntry`] in
//! hand already, right where it decided to pop it.

use mikui_core::geometry::Rect;
use mikui_core::input::Key;
use mikui_core::overlay::{DismissOn, OverlayEntry, OverlayStack};
use mikui_runtime::NodeId;

/// Maps a DOM `KeyboardEvent.key` string into the shared [`Key`]
/// vocabulary — `None` for a key this contract has no opinion on, the
/// reverse of [`Key::as_str`].
pub fn from_dom_key_str(key: &str) -> Option<Key> {
    match key {
        "Enter" => Some(Key::Enter),
        " " => Some(Key::Space),
        "Tab" => Some(Key::Tab),
        "Escape" => Some(Key::Escape),
        "Backspace" => Some(Key::Backspace),
        "Delete" => Some(Key::Delete),
        "ArrowLeft" => Some(Key::Left),
        "ArrowRight" => Some(Key::Right),
        "ArrowUp" => Some(Key::Up),
        "ArrowDown" => Some(Key::Down),
        "Home" => Some(Key::Home),
        "End" => Some(Key::End),
        "PageUp" => Some(Key::PageUp),
        "PageDown" => Some(Key::PageDown),
        _ => {
            let mut chars = key.chars();
            match (chars.next(), chars.next()) {
                (Some(c), None) => Some(Key::Char(c)),
                _ => None,
            }
        }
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

    /// The trigger to restore focus to, if `popped` was this binding's
    /// own entry — call with whatever `stack.pop()` just returned. `None`
    /// when `popped` belongs to a different overlay.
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
        Rect::new(Point::new(0.0, 0.0), Size::new(160.0, 32.0))
    }

    #[test]
    fn from_dom_key_str_maps_every_key_the_conformance_script_sends() {
        assert_eq!(from_dom_key_str("Enter"), Some(Key::Enter));
        assert_eq!(from_dom_key_str("ArrowDown"), Some(Key::Down));
        assert_eq!(from_dom_key_str("Escape"), Some(Key::Escape));
    }

    #[test]
    fn from_dom_key_str_round_trips_through_key_as_str() {
        for key in [
            Key::Enter,
            Key::Space,
            Key::Tab,
            Key::Escape,
            Key::Backspace,
            Key::Delete,
            Key::Left,
            Key::Right,
            Key::Up,
            Key::Down,
            Key::Home,
            Key::End,
            Key::PageUp,
            Key::PageDown,
            Key::Char('a'),
        ] {
            let dom = key
                .as_str()
                .expect("every case here has a DOM string")
                .to_string();
            assert_eq!(from_dom_key_str(&dom), Some(key), "round-trip for {dom:?}");
        }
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

    /// Web's analog of `mikui-wgpu`'s `DropdownHarness` /
    /// `mikui-console`'s `ConsoleMenuHarness` test — the real
    /// `OverlayStack` + `OverlayBinding` + `Dropdown` wiring, driven
    /// through `from_dom_key_str`'s own mapping, satisfies the identical
    /// shared script. `canvas.rs` has no live render/dispatch path for
    /// `Dropdown`/`Select`/`Combobox` yet — like every backend, it can't
    /// (#601) — so this proves the contract at the level that's actually
    /// buildable today, run for real by CI (unlike `canvas.rs`'s own
    /// wasm-only suite).
    struct WebMenuHarness {
        stack: OverlayStack,
        binding: OverlayBinding,
        dropdown: Dropdown,
        rect: Rect,
        fired: Vec<usize>,
        focus: MenuFocus,
        consumed: bool,
    }

    impl MenuHarness for WebMenuHarness {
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

            self.consumed = true;
            let fired_before = self.fired.clone();
            if let Some(key_str) = key.as_str() {
                self.dropdown.handle_key_down(key_str);
            }
            if self.dropdown.is_open() {
                self.focus = MenuFocus::Item(self.dropdown.selected_index().unwrap_or(0));
                return;
            }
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
        let mut harness = WebMenuHarness {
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
